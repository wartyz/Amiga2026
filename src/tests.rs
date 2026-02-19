#[cfg(test)]
mod tests {
    use crate::amiga500::Amiga500;
    use m68k::AddressBus;
    use m68k::{CpuCore, CpuType, StepResult};
    use crate::denise::Denise;

    #[test]
    fn test_interrupt_level_arbitration() {
        let mut bus = Amiga500::new();

        // 1. Situación Inicial: Todo apagado
        assert_eq!(bus.get_interrupt_level(), 0, "Debería ser 0 si no hay nada activo");

        // 2. Encendemos el Interruptor Maestro (INTENA Bit 14)
        // Y habilitamos las interrupciones de Puertos/CIA (Nivel 2 - Bit 3)
        // $C008 = Set(1) | Master(1) | Ports(0000 1000)
        bus.write_word(0xDFF09A, 0xC008);

        // Aún no debería haber nivel, porque nadie ha pedido interrupción (INTREQ vacío)
        assert_eq!(bus.get_interrupt_level(), 0, "INTENA activo pero INTREQ vacío -> Nivel 0");

        // 3. Simulamos que la CIA pide paso (INTREQ Bit 3)
        // $8008 = Set(1) | Ports(0000 1000)
        bus.write_word(0xDFF09C, 0x8008);

        // ¡AHORA SÍ! Debería devolvernos Nivel 2
        assert_eq!(bus.get_interrupt_level(), 2, "INTENA + INTREQ en bit 3 -> Debería dar Nivel 2");

        // 4. Prueba de Prioridad: Añadimos una VBLANK (Nivel 3)
        // Habilitamos VBlank en INTENA ($C020) y lo pedimos en INTREQ ($8020)
        bus.write_word(0xDFF09A, 0xC020);
        bus.write_word(0xDFF09C, 0x8020);

        // Ahora hay Nivel 2 y Nivel 3 activos. Debería ganar el 3.
        assert_eq!(bus.get_interrupt_level(), 3, "VBlank (3) debería ganar a CIA (2)");
    }

    #[test]
    fn test_copper_execution() {
        let mut bus = Amiga500::new();

        // Desactivar overlay para que read_word lea de RAM
        bus.overlay = false;

        // DIAGNÓSTICO TEMPORAL
        println!("Datos escritos en RAM:");
        println!("  [$010000] = ${:04X}", bus.read_word(0x010000));
        println!("  [$010002] = ${:04X}", bus.read_word(0x010002));
        println!("  [$010004] = ${:04X}", bus.read_word(0x010004));
        println!("  [$010006] = ${:04X}", bus.read_word(0x010006));
        println!("Overlay activo: {}", bus.overlay);

        // 1. Escribir un mini-programa de Copper en la RAM (Chip RAM $0000)
        // Instrucción: MOVE $0FFF, $DFF180 (Poner fondo BLANCO)
        // Opcode Copper: Pal1=Reg+WaitBit(0), Pal2=Data
        // $0180 (COLOR00) -> MOVE a $180

        // Escribimos en $10000 (un lugar seguro de la RAM)
        let prog_addr = 0x10000;

        // Instrucción 1: MOVE $0FFF a COLOR00 ($0180)
        bus.write_word(prog_addr, 0x0180);     // Registro destino
        bus.write_word(prog_addr + 2, 0x0FFF); // Dato (Blanco)

        // Instrucción 2: END (FFFF FFFE)
        bus.write_word(prog_addr + 4, 0xFFFF);
        bus.write_word(prog_addr + 6, 0xFFFE);

        // 2. Configurar el Copper para apuntar a nuestro programa
        bus.write_word(0xDFF080, 0x0001); // COP1LCH (High)
        bus.write_word(0xDFF082, 0x0000); // COP1LCL (Low) -> $10000

        // 3. ¡Arrancar Copper! (Escribir en COPJMP1 triggers start)
        // Importante: Habilitar DMA de Copper en DMACON ($0280 = Set | DMAEN | COPEN)
        bus.write_word(0xDFF096, 0x8280);
        bus.write_word(0xDFF088, 0x0000); // Strobe COPJMP1

        assert!(bus.copper.enabled, "El Copper debería estar habilitado");
        assert!(!bus.copper.waiting, "El Copper no debería estar esperando");

        // 4. Ejecutar un paso del Copper
        bus.run_copper();

        // 5. Verificación: ¿Ha cambiado el color de fondo?
        // El array custom_regs guarda los valores. $180/2 es el índice.
        let color_val = bus.custom_regs[0x180 / 2];
        assert_eq!(color_val, 0x0FFF, "El Copper debería haber puesto el fondo blanco ($0FFF)");

        // Verificar que el PC ha avanzado (instrucción ocupa 4 bytes)
        assert_eq!(bus.copper.pc, prog_addr + 4, "El PC del Copper debería haber avanzado");
    }

    #[test]
    fn test_copper_wait_logic() {
        let mut bus = Amiga500::new();

        // Desactivar overlay para que read_word lea de RAM
        bus.overlay = false;

        // 1. Programa Copper: WAIT V=$50 (Línea 80), H=$10
        // Instrucción: $5011, $FFFE (El bit 0 a 1 indica WAIT)
        let prog_addr = 0x20000;
        bus.write_word(prog_addr, 0x5011);
        bus.write_word(prog_addr + 2, 0xFFFE);

        // Instrucción 2: MOVE blanco al fondo (Para saber que ha pasado el Wait)
        bus.write_word(prog_addr + 4, 0x0180);
        bus.write_word(prog_addr + 6, 0x0FFF);

        // Instrucción 3: END
        bus.write_word(prog_addr + 8, 0xFFFF);
        bus.write_word(prog_addr + 10, 0xFFFE);

        // 2. Apuntar y Arrancar Copper
        bus.write_word(0xDFF080, (prog_addr >> 16) as u16);
        bus.write_word(0xDFF082, (prog_addr & 0xFFFF) as u16);
        bus.write_word(0xDFF096, 0x8280); // DMAEN + COPEN
        bus.write_word(0xDFF088, 0x0000); // Strobe

        // 3. Situación A: El rayo está ARRIBA (Línea 0)
        bus.v_cnt = 0;
        bus.h_cnt = 0;

        // Ejecutamos. Debería leer el WAIT y PAUSARSE.
        bus.run_copper();

        assert!(bus.copper.waiting, "El Copper debería estar en modo ESPERA (Waiting)");
        assert_eq!(bus.copper.pc, prog_addr + 4, "El PC debería apuntar a la siguiente instr, pero pausado");

        // Verificamos que NO ha ejecutado la siguiente instrucción (Fondo sigue negro)
        assert_eq!(bus.custom_regs[0x180 / 2], 0x0000, "No debería haber cambiado el color todavía");

        // 4. Situación B: El rayo llega a la línea 80 (V=$50)
        bus.v_cnt = 0x50;
        bus.h_cnt = 0x12; // Un poco más allá de H=$10

        // Ejecutamos. Debería DESPERTARSE y ejecutar el MOVE.
        bus.run_copper();

        assert!(!bus.copper.waiting, "El Copper ya no debería estar esperando");
        // CICLO 2: Ejecutar la instrucción pendiente (El MOVE)
        bus.run_copper();
        assert_eq!(bus.custom_regs[0x180 / 2], 0x0FFF, "El color debería haber cambiado a blanco");
    }

    #[test]
    fn test_memory_overlay_switch() {
        let mut bus = Amiga500::new();

        // 1. Estado Inicial: Overlay ACTIVO (True)
        // Escribimos en la RAM física en la dirección 0
        bus.ram[0] = 0xAA;
        bus.ram[1] = 0xBB;

        // Como el Overlay está activo, al leer 0x0 deberíamos ver la ROM, NO la RAM.
        // (Asumimos que tu ROM empieza con algo estándar, o al menos no es 0xAABB si no hay ROM cargada)
        // Nota: Si no tienes fichero ROM, tu código devuelve 0xFF o 0xFFFF.
        let val_overlay = bus.read_word(0x000000);
        assert_ne!(val_overlay, 0xAABB, "Con Overlay activo, no deberíamos leer lo que escribimos en RAM");

        // 2. Apagar Overlay (Escribir en CIA-A Port A)
        // El bit 0 controla el overlay. Escribimos 2 (Bit 0 = 0 -> Overlay OFF)
        // La dirección es $BFE001.
        bus.write_byte(0xBFE001, 0x02); // o 0x03, bit 0 = 1 desactiva overlay

        // Verificamos flag interno
        assert_eq!(bus.overlay, false, "El flag de overlay interno debería ser false");

        // 3. Leer de nuevo 0x000000
        // Ahora sí deberíamos ver la RAM
        let val_ram = bus.read_word(0x000000);
        assert_eq!(val_ram, 0xAABB, "Con Overlay inactivo, deberíamos leer la RAM ($AABB)");
    }

    #[test]
    fn test_blitter_busy_flag() {
        let mut bus = Amiga500::new();

        // Disparamos una copia (aunque sea vacía) escribiendo en BLTSIZE
        bus.write_word(0xDFF058, 0x0041);

        // Ahora el bit DEBE estar a 1
        let dmaconr = bus.read_word(0xDFF002);
        assert!((dmaconr & 0x4000) != 0, "El bit BBUSY debería estar a 1");

        // Simulamos que termina la operación (Limpieza manual para el test)
        bus.custom_regs[0x002 / 2] &= !0x4000;
        let dmaconr_after = bus.read_word(0xDFF002);
        assert!((dmaconr_after & 0x4000) == 0, "El bit BBUSY debería haberse limpiado");
    }

    #[test]
    fn test_denise_planar_decoding() {
        let mut bus = Amiga500::new();

        // 1. Configurar Denise para 2 Bitplanes (4 Colores)
        // BPLCON0 ($100): Bit 12-14 = Número de planos.
        // 2 planos -> 010 -> 0x2000
        bus.denise.bpl_con0 = 0x2000;

        // 2. Definir dónde están los planos en la RAM
        let plane0_addr = 0x10000;
        let plane1_addr = 0x10004; // Un poco más lejos

        bus.denise.bpl_ptr[0] = plane0_addr;
        bus.denise.bpl_ptr[1] = plane1_addr;

        // 3. Escribir "Gráficos" en la RAM
        // Queremos probar el Píxel 0.
        // Bitplane 0: Ponemos el bit 7 a 1 (1xxxxxxx) -> Aporta +1 al color
        // Bitplane 1: Ponemos el bit 7 a 1 (1xxxxxxx) -> Aporta +2 al color
        // Resultado esperado: Color 3 (1+2).

        bus.ram[plane0_addr as usize] = 0x80; // 1000 0000
        bus.ram[plane1_addr as usize] = 0x80; // 1000 0000

        // 4. Preguntar a Denise: "¿Qué color es el píxel 0?"
        // Nota: h_cnt = 0
        let color_idx = bus.denise.get_pixel_color(&bus.ram, 0, 0);

        // 5. Verificación
        assert_eq!(color_idx, 3, "Los planos 0 y 1 activados deberían dar color 3");

        // --- PRUEBA 2: Píxel diferente ---
        // Vamos al píxel 1 (el siguiente bit).
        // Bitplane 0: bit 6 a 1 (x1xxxxxx) -> +1
        // Bitplane 1: bit 6 a 0 (x0xxxxxx) -> +0
        // Resultado esperado: Color 1.
        bus.ram[plane0_addr as usize] |= 0x40; // Añadimos bit
        bus.ram[plane1_addr as usize] &= !0x40; // Aseguramos 0

        // Preguntamos por el píxel 1 (h_cnt = 1)
        let color_idx_2 = bus.denise.get_pixel_color(&bus.ram, 1, 0);
        assert_eq!(color_idx_2, 1, "Solo plano 0 activado debería dar color 1");
    }

    #[test]
    fn test_denise_screen_geometry() {
        let mut bus = Amiga500::new();

        // 1. Configuración Típica de Pantalla (Kickstart 1.3)
        // Ventana de visualización estándar (320x256)
        // DIWSTRT ($8E): v=$2C (44), h=$81 (129)
        // DIWSTOP ($90): v=$F4 (244), h=$C1 (193 + 256 = 449)
        bus.write_word(0xDFF08E, 0x2C81);
        bus.write_word(0xDFF090, 0xF4C1);

        // 2. Probamos un punto en el BORDE IZQUIERDO (h=0)
        // Debería ser INVISIBLE (Borde)
        let visible_left = bus.denise.is_visible(0, 100);
        assert!(!visible_left, "El píxel 0 debería ser borde (invisible)");

        // 3. Probamos un punto en el CENTRO de la pantalla
        // h=160 (aprox), v=100
        // Nota: h_cnt en tu emulador va de 0 a 227 (Low Res) o 454 (Hi Res).
        // Ajustamos la prueba a tu lógica interna.
        let visible_center = bus.denise.is_visible(160, 100);

        // Si usas la simplificación "return true" que pusimos antes, esto pasará siempre.
        // Pero lo correcto es que is_visible respete la ventana.
        assert!(visible_center, "El centro de la pantalla debería ser visible");

        // 4. Probamos el BORDE DE ABAJO (v=300)
        let visible_bottom = bus.denise.is_visible(160, 300);
        assert!(!visible_bottom, "La línea 300 debería ser borde (invisible)");
    }

    #[test]
    fn test_interrupt_vector_integrity() {
        let mut bus = Amiga500::new();

        // 1. El vector de VBLANK (Nivel 3) está en la dirección 0x00006C
        // Como el Overlay está activo al arranque, debería leer de la ROM.
        let vector_addr = bus.read_long(0x00006C);

        println!("Vector VBLANK (0x6C) apunta a: ${:08X}", vector_addr);

        // 2. Verificaciones
        assert_ne!(vector_addr, 0, "El vector no puede ser 0 (Eso sería un RESET)");
        assert_ne!(vector_addr, 0xFFFFFFFF, "El vector no puede ser basura (FF)");

        // 3. Kickstart 1.3 suele apuntar a la zona $FCxxxx o $F8xxxx
        let high_byte = (vector_addr >> 16) as u16;
        assert!(high_byte >= 0xF8, "El vector debería apuntar a la ROM ($F8xxxx - $FCxxxx), pero apunta a ${:04X}xxxx", high_byte);
    }

    #[test]
    fn test_system_spy_dump() {
        use crate::amiga500::Amiga500;
        use m68k::{CpuCore, CpuType, StepResult};

        let mut bus = Amiga500::new();
        let mut cpu = CpuCore::new();
        cpu.set_cpu_type(CpuType::M68000);
        cpu.reset(&mut bus);

        // Importante: Overlay OFF para simular arranque real
        // Aunque la Kickstart lo hace, lo forzamos por seguridad para el test
        // (En ejecución real lo hace la ROM, no te preocupes)

        println!("--- INICIO DEL DIAGNÓSTICO ---");

        // Ejecutamos durante ~500.000 ciclos (lo suficiente para que la ROM arranque el video)
        let mut total_cycles = 0;
        let max_cycles = 500_000;

        while total_cycles < max_cycles {
            match cpu.step(&mut bus) {
                StepResult::Ok { cycles } => {
                    total_cycles += cycles as u64;

                    bus.cia_a.update(cycles as u32);

                    // Gestión simplificada de interrupciones para el test
                    if bus.cia_a.timer_a_irq {
                        bus.request_interrupt(0x0008);
                        bus.cia_a.timer_a_irq = false;
                    }

                    // VBlank simulado cada 28000 ciclos aprox (PAL)
                    // No necesitamos precisión de píxel aquí, solo que avance el soft
                    if total_cycles % 28000 < cycles as u64 {
                        bus.vblank();
                        // Auto-ack simulado para no depender del read_byte aquí
                    }

                    // IMPORTANTE: El emulador real usa get_interrupt_level
                    cpu.int_level = bus.get_interrupt_level() as u32;

                    // Si el Copper está activo, avanzamos su PC (simulacro rápido)
                    if bus.custom_regs[0x02 / 2] & 0x0080 != 0 { // DMACON bit 7 (COPEN)
                        // No simulamos todo el copper frame a frame para ir rápido,
                        // pero confiamos en que 'bus.run_copper()' en el main loop hace su trabajo.
                    }
                }
                _ => break,
            }
        }

        println!("--- ESTADO TRAS {} CICLOS ---", total_cycles);

        // 1. ¿A dónde apunta Denise? (Bitplane Pointers)
        // BPL1PTH ($0E0) y BPL1PTL ($0E2)
        let bpl1_high = bus.custom_regs[0x0E0 / 2];
        let bpl1_low = bus.custom_regs[0x0E2 / 2];
        let bpl1_addr = ((bpl1_high as u32) << 16) | (bpl1_low as u32);

        println!("1. Denise BPL1PT apunta a: ${:08X}", bpl1_addr);

        if bpl1_addr == 0 {
            println!("   ⚠️ ERROR: Denise no sabe dónde mirar. El Copper no ha cargado los punteros.");
        } else if bpl1_addr > 0x80000 {
            println!("   ⚠️ ERROR: Denise apunta fuera de la Chip RAM.");
        } else {
            // 2. ¿Qué hay en esa dirección de memoria?
            println!("2. Inspeccionando RAM en ${:08X}...", bpl1_addr);
            let byte1 = bus.ram[bpl1_addr as usize];
            let byte2 = bus.ram[bpl1_addr as usize + 1];
            let byte3 = bus.ram[bpl1_addr as usize + 2];
            let byte4 = bus.ram[bpl1_addr as usize + 3];

            println!("   Datos: {:02X} {:02X} {:02X} {:02X} ...", byte1, byte2, byte3, byte4);

            if byte1 == 0 && byte2 == 0 && byte3 == 0 && byte4 == 0 {
                println!("   ⚠️ ERROR CRÍTICO: La RAM está VACÍA (todo ceros).");
                println!("   Causa probable: El BLITTER no está copiando los datos.");
            } else {
                println!("   ✅ OK: Hay datos gráficos en la RAM.");
                println!("   Si ves esto y la pantalla sigue blanca, revisa BPLCON0.");
            }
        }

        // 3. Estado de BPLCON0 (Configuración de planos)
        let bplcon0 = bus.custom_regs[0x100 / 2];
        println!("3. BPLCON0: ${:04X}", bplcon0);
        let planes = (bplcon0 & 0x7000) >> 12;
        println!("   Planos activos: {}", planes);

        if planes == 0 {
            println!("   ⚠️ ERROR: 0 Planos activos. Denise está apagada.");
        }
    }

    #[test]
    fn test_hand_loading_mechanics() {
        let mut bus = Amiga500::new();

        // 1. Preparar ROM
        bus.rom[0] = 0x12;
        bus.rom[1] = 0x34;
        bus.rom[2] = 0x56;
        bus.rom[3] = 0x78;

        // 2. Probar Espejado
        bus.write_byte(0x080000, 0xEE);
        assert_eq!(bus.ram[0], 0xEE);

        // 3. Configurar Blitter
        let rom_src = 0xF80000;
        let ram_dst = 0x001000;

        bus.write_word(0xDFF050, (rom_src >> 16) as u16);
        bus.write_word(0xDFF052, (rom_src & 0xFFFF) as u16);
        bus.write_word(0xDFF054, (ram_dst >> 16) as u16);
        bus.write_word(0xDFF056, (ram_dst & 0xFFFF) as u16);

        // 4. Ejecutar (1x2 palabras)
        bus.write_word(0xDFF058, 0x0042);

        // --- CORRECCIÓN CRÍTICA ---
        bus.overlay = false; // Desactivar overlay para ver la RAM en 0x1000
        // --------------------------

        let word1 = bus.read_word(ram_dst);
        assert_eq!(word1, 0x1234, "Fallo: se leyó el valor de la ROM ({}) en vez de la RAM (0x1234)", word1);
    }

    #[test]
    fn test_denise_stress_max_planes() {
        // 1. Instanciamos solo Denise, sin Amiga500 completo
        let mut denise = Denise::new();

        // 2. Creamos una "RAM de mentira" (Buffer) de solo 1KB para el test
        let mut fake_ram = vec![0u8; 1024];

        // 3. Configuración intensiva: 6 Bitplanes activos (EHB - Extra Half Brite)
        // Registro BPLCON0: Bit 12-14 = 110 (6 planos)
        denise.bpl_con0 = 0x6000;

        // 4. Llenamos la RAM con un patrón conocido en diferentes direcciones
        // Simulamos que los 6 planos apuntan a sitios distintos
        for i in 0..6 {
            let addr = i * 100;
            denise.bpl_ptr[i] = addr as u32;
            // Ponemos el bit 7 a '1' en todos los planos para el primer píxel
            fake_ram[addr] = 0x80;
        }

        // 5. PRUEBA DE FUEGO: ¿Qué color sale si todos los bits están a 1?
        // h_cnt = 0 (primer bit del byte), v_cnt = 0
        let color = denise.get_pixel_color(&fake_ram, 0, 0);

        // Si los 6 planos aportan un bit a '1', el resultado debe ser (2^6)-1 = 63
        assert_eq!(color, 63, "Denise falló al combinar los 6 bitplanes simultáneos");

        println!(" -> [TEST] Denise decodificó color {} con 6 planos correctamente.", color);
    }

    #[test]
    fn test_denise_horizontal_delay() {
        let mut denise = Denise::new();
        let mut fake_ram = vec![0u8; 100];

        // 1. Ponemos un patrón en RAM: 10101010 ($AA)
        fake_ram[0] = 0xAA;
        denise.bpl_ptr[0] = 0;
        denise.bpl_con0 = 0x1000; // 1 plano activo

        // 2. CASO A: Sin delay (BPLCON1 = 0)
        // El píxel 0 debería ser el bit 7 de $AA -> 1
        denise.bpl_con1 = 0x0000;
        let color_a = denise.get_pixel_color(&fake_ram, 0, 0);
        assert_eq!(color_a, 1, "Error: El píxel 0 sin delay debería ser 1");

        // 3. CASO B: Delay de 1 píxel (BPLCON1 = 1)
        // Ahora el píxel 0 de la pantalla debería mostrar lo que ANTES era el bit anterior.
        // Como no hay nada antes del bit 7, debería salir un 0 (o el bit desplazado).
        // El píxel 1 de la pantalla ahora debería mostrar el bit 7.
        denise.bpl_con1 = 0x0001;
        let color_b = denise.get_pixel_color(&fake_ram, 1, 0);
        assert_eq!(color_b, 1, "Error: El delay de 1 píxel no desplazó el bit 7 a la posición X=1");

        println!(" -> [TEST] Denise Scroll Fino: OK");
    }

    #[test]
    fn test_denise_hires_mode() {
        let mut denise = Denise::new();
        let mut fake_ram = vec![0u8; 100];

        // 1. Patrón: 11001100 ($CC)
        fake_ram[0] = 0xCC;
        denise.bpl_ptr[0] = 0;

        // 2. CASO A: Lowres (320px) - Bit 15 = 0
        denise.bpl_con0 = 0x1000; // 1 plano, Hires OFF
        let color_low = denise.get_pixel_color(&fake_ram, 0, 0);
        // En Lowres, h_cnt=0 es el bit 7. h_cnt=1 sigue siendo el bit 7 o el 6 según el reloj.
        // Pero en tu emulador, h_cnt suele avanzar por ciclo de CPU.
        assert_eq!(color_low, 1, "En Lowres h_cnt=0 debe ser bit 7 (1)");

        // 3. CASO B: Hires (640px) - Bit 15 = 1
        // Aquí es donde Denise debe cambiar su escala.
        denise.bpl_con0 = 0x9000; // 1 plano, Hires ON (Bit 15 set)

        // En Hires, el h_cnt se procesa de forma que cubrimos 16 píxeles por palabra en lugar de 8.
        let pixel0 = denise.get_pixel_color(&fake_ram, 0, 0); // Bit 7
        let pixel1 = denise.get_pixel_color(&fake_ram, 1, 0); // Bit 6

        assert_eq!(pixel0, 1, "Hires Píxel 0 debe ser 1");
        assert_eq!(pixel1, 1, "Hires Píxel 1 debe ser 1 (bit 6)");

        println!(" -> [TEST] Denise Hires Mode: OK");
    }

    #[test]
    fn test_denise_sprite_rendering() {
        let mut denise = Denise::new();
        let fake_ram = vec![0u8; 100];

        // 1. Configuramos un fondo de color 1
        denise.bpl_con0 = 0x1000; // 1 plano
        // No necesitamos RAM real, simulamos que el bitplane daría color 1

        // 2. Cargamos datos en el Sprite 0 (Registros $144 y $146)
        // El Sprite 0 usa los registros de datos directamente.
        // Simulamos que el primer píxel del sprite tiene color (bits activados)
        denise.spr_dat[0][0] = 0x8000; // Plano A del Sprite: Bit 15 activo
        denise.spr_dat[0][1] = 0x0000; // Plano B del Sprite: Bit 15 inactivo
        // Resultado: Color 1 de Sprite (que corresponde a la paleta de colores 17-19)

        // 3. PRUEBA: ¿Qué color tiene el píxel X=0?
        // Los Sprites tienen prioridad sobre los bitplanes.
        let color = denise.get_combined_color(&fake_ram, 0, 0);

        // En Amiga, el color 1 del Sprite 0 se mapea internamente
        // para que el motor de renderizado sepa que es un Sprite.
        assert!(color >= 16, "Denise debería devolver un color de la paleta de sprites (>=16)");

        println!(" -> [TEST] Denise Sprite Rendering: OK");
    }

    #[test]
    fn test_denise_collision_detection() {
        let mut denise = Denise::new();
        // 1. Necesitamos al menos 40 bytes para representar una línea de 320px
        let mut fake_ram = vec![0u8; 100];

        // 2. Dibujamos algo en el Bitplane 0
        denise.bpl_con0 = 0x1000; // 1 plano activo
        denise.bpl_ptr[0] = 0;    // Apunta al inicio de fake_ram

        // IMPORTANTE: Ponemos el bit 7 a 1 en el primer byte para que haya "materia"
        fake_ram[0] = 0x80;

        // 3. Colocamos datos en el Sprite 0 en la misma posición (Bit 15 es el primer píxel)
        denise.spr_dat[0][0] = 0x8000;

        // 4. Ejecutamos el renderizado del píxel X=0
        // Usamos mut porque la colisión altera el estado interno de clxdat
        let _ = denise.get_combined_color(&fake_ram, 0, 0);

        // 5. Verificación
        assert!((denise.clxdat & 0x0001) != 0, "Denise no detectó la colisión: bg_color fue 0 o sprite fue 0");

        println!(" -> [TEST] Denise Collision Detection: OK");
    }

    #[test]
    fn test_copper_raster_timing() {
        let mut bus = Amiga500::new();

        // Desactivar overlay para que read_word lea de RAM
        bus.overlay = false;
        bus.write_word(0xDFF096, 0x8280); // Activar DMA Copper

        let prog_addr = 0x1000;
        bus.write_word(prog_addr, 0x0A65);     // WAIT
        bus.write_word(prog_addr + 2, 0xFFFE); // Máscara
        bus.write_word(prog_addr + 4, 0x0180); // MOVE
        bus.write_word(prog_addr + 6, 0x0F00);

        // BLOQUE NUEVO: Forzar al Copper a ir a 0x1000
        bus.write_word(0xDFF080, 0x0000); // High
        bus.write_word(0xDFF082, 0x1000); // Low
        bus.write_word(0xDFF088, 0x0000); // COPJMP1 (Disparar)

        bus.v_cnt = 5;
        bus.h_cnt = 0;
        bus.run_copper();

        assert!(bus.copper.waiting, "PC: {:08X}, IR1: {:04X}", bus.copper.pc, bus.copper.ir1);
    }

    #[test]
    fn test_copper_skip_logic() {
        let mut bus = Amiga500::new();
        // Desactivar overlay para que read_word lea de RAM
        bus.overlay = false;

        bus.write_word(0xDFF096, 0x8280);

        let prog_addr = 0x2000;
        // SKIP si V >= 20.
        // Usamos 0x7FFF en la segunda palabra:
        // Bit 0 = 1 (SKIP), bits superiores = 1 (Máscara completa para V y H)
        bus.write_word(prog_addr, 0x1401);
        bus.write_word(prog_addr + 2, 0x7FFF); // Máscara total + flag SKIP
        bus.write_word(prog_addr + 4, 0x0180);
        bus.write_word(prog_addr + 6, 0x000F);
        bus.write_word(prog_addr + 8, 0x0182);
        bus.write_word(prog_addr + 10, 0x00F0);
        bus.write_word(prog_addr + 12, 0xFFFF);
        bus.write_word(prog_addr + 14, 0xFFFE);

        // Inicializar Copper
        bus.write_word(0xDFF080, (prog_addr >> 16) as u16);
        bus.write_word(0xDFF082, (prog_addr & 0xFFFF) as u16);
        bus.write_word(0xDFF088, 0x0000);

        bus.v_cnt = 25; // Estamos después de la línea 20
        bus.h_cnt = 0;

        bus.run_copper(); // Procesa el SKIP: (25 & 0x7F) > (20 & 0x7F) -> TRUE -> PC += 8
        bus.run_copper(); // Debería ejecutar el MOVE de 0x182

        let val = bus.read_word(0xDFF182);
        assert_eq!(val, 0x00F0, "El Copper falló el SKIP. Valor en 182: {:04X}", val);
    }

    #[test]
    fn test_copper_masking_precision() {
        let mut bus = Amiga500::new();
        // Desactivar overlay para que read_word lea de RAM
        bus.overlay = false;

        bus.write_word(0xDFF096, 0x8280); // DMA On

        let prog_addr = 0x3000;
        // WAIT: Línea 15 ($0F), Posición Horizontal ignorada ($00)
        // IR2: Máscara Vertical $7F (compara todo), Máscara Horizontal $00 (ignora todo)
        // Dato en IR1: 0x0F01 (Línea 15, Bit 0 = 1)
        // Dato en IR2: 0x7F00 (Máscara V = 0x7F, Máscara H = 0x00)
        bus.write_word(prog_addr, 0x0F01);
        bus.write_word(prog_addr + 2, 0x7F00);
        bus.write_word(prog_addr + 4, 0x0180); // MOVE COLOR00
        bus.write_word(prog_addr + 6, 0x0AAA); // Gris

        bus.write_word(0xDFF080, (prog_addr >> 16) as u16);
        bus.write_word(0xDFF082, (prog_addr & 0xFFFF) as u16);
        bus.write_word(0xDFF088, 0x0000); // Start

        // CASO: Estamos en la línea 15, pero en el Píxel 0 (H=0).
        // Sin máscara horizontal, un WAIT normal a veces espera a una posición H específica.
        // Con máscara H=0, debe despertar inmediatamente en cuanto v_cnt sea 15.
        bus.v_cnt = 15;
        bus.h_cnt = 0;

        bus.run_copper(); // Debería procesar el WAIT y NO entrar en waiting (porque ya llegó)

        assert!(!bus.copper.waiting, "El Copper debería haber despertado inmediatamente por la máscara");

        bus.run_copper(); // Ejecuta el MOVE
        assert_eq!(bus.custom_regs[0x180 / 2], 0x0AAA, "El Copper no ejecutó el MOVE tras el WAIT enmascarado");

        println!(" -> [TEST] Copper Masking (HE/VE): OK");
    }

    #[test]
    fn test_copper_blitter_sync() {
        let mut bus = Amiga500::new();
        // Desactivar overlay para que read_word lea de RAM
        bus.overlay = false;

        // Activar DMA: Master (bit 9), Copper (bit 7), Blitter (bit 6)
        // 0x8000 | 0x0200 | 0x0080 | 0x0040 = 0x82C0
        bus.write_word(0xDFF096, 0x82C0);

        // 1. Simulamos que el Blitter está OCUPADO
        // El registro DMACONR ($DFF002) devuelve el estado del DMA.
        // Bit 14 (BBUSY) indica si el Blitter está trabajando.
        bus.custom_regs[0x002 / 2] = 0x4000;

        let prog_addr = 0x5000;
        // WAIT: Línea 10, pero con BFD=0 (Bit 15 de IR2)
        // IR1: 0x0A01 (Línea 10, Wait activo)
        // IR2: 0x7F00 (Máscaras al máximo, Bit 15=0 para esperar al Blitter)
        bus.write_word(prog_addr, 0x0A01);
        bus.write_word(prog_addr + 2, 0x7F00);
        bus.write_word(prog_addr + 4, 0x0180); // MOVE COLOR00
        bus.write_word(prog_addr + 6, 0x0F00); // Rojo

        bus.write_word(0xDFF080, (prog_addr >> 16) as u16);
        bus.write_word(0xDFF082, (prog_addr & 0xFFFF) as u16);
        bus.write_word(0xDFF088, 0x0000); // Disparar Copper

        // Situamos el rayo en la línea 15 (Ya pasó el objetivo de la línea 10)
        bus.v_cnt = 15;
        bus.h_cnt = 0;

        // Ejecución 1: El rayo llegó, pero el Blitter está BUSY.
        bus.run_copper();
        assert!(bus.copper.waiting, "El Copper debería seguir esperando porque el Blitter está ocupado");
        assert_ne!(bus.custom_regs[0x180 / 2], 0x0F00, "El Copper no respetó el bit BFD");

        // Ejecución 2: Liberamos el Blitter (BBUSY = 0)
        bus.custom_regs[0x002 / 2] = 0x0000;
        bus.run_copper(); // Ahora debe despertar al detectar BBUSY=0
        bus.run_copper(); // Ejecuta la instrucción MOVE

        assert_eq!(bus.custom_regs[0x180 / 2], 0x0F00, "El Copper no despertó tras terminar el Blitter");
        println!(" -> [TEST] Copper Blitter Sync (BFD): OK");
    }

    /*#[test]
    fn test_blitter_area_fill() {
        let mut bus = Amiga500::new();
        bus.write_word(0xDFF096, 0x8240); // DMA Blitter On

        // IMPORTANTE: Desactivar Overlay para leer la RAM en 0x10000
        bus.overlay = false;

        let ram_addr = 0x10000;
        // 1. Limpiamos la zona de trabajo
        for i in 0..10 { bus.write_word(ram_addr + (i * 2), 0); }

        // 2. Configuramos Blitter para FILL MODE
        // BLTCON0: $0F00 (Canales A,B,C,D pero Minterm 0)
        // BLTCON1: $000C (Bit 3: Inclusive Fill, Bit 2: FCI=1)
        bus.write_word(0xDFF040, 0x0F00);
        bus.write_word(0xDFF042, 0x000C);

        // Punteros
        bus.write_word(0xDFF054, (ram_addr >> 16) as u16);
        bus.write_word(0xDFF056, (ram_addr & 0xFFFF) as u16);

        // 3. Disparar: 1 línea x 1 palabra
        // Con Minterm 0 (input=0) y FCI=1, el resultado debe ser FFFF
        bus.write_word(0xDFF058, (1 << 6) | 1);

        // 4. Verificación
        let result = bus.read_word(ram_addr);
        assert_eq!(result, 0xFFFF,
                   "El Blitter Fill falló. Resultado: {:04X}", result);

        println!(" -> [TEST] Agnus Blitter Area Fill: OK");
    }
*/
    #[test]
    fn test_system_spy_dump2() {
        use crate::amiga500::Amiga500;
        use m68k::{CpuCore, CpuType, StepResult};

        let mut bus = Amiga500::new();
        let mut cpu = CpuCore::new();
        cpu.set_cpu_type(CpuType::M68000);
        cpu.reset(&mut bus);

        // --- CONFIGURACIÓN MANUAL PARA EL DIAGNÓSTICO ---
        // 1. Activar 1 Bitplane en BPLCON0 ($DFF100) -> Valor $1200 (Bit 12=1)
        bus.write_word(0xDFF100, 0x1200);

        // 2. Apuntar BPL1PT ($DFF0E0/$DFF0E2) a la dirección $10000
        bus.write_word(0xDFF0E0, 0x0001); // High
        bus.write_word(0xDFF0E2, 0x0000); // Low

        // 3. Llenar la RAM en esa dirección con un patrón de prueba
        bus.ram[0x10000] = 0xAA;
        bus.ram[0x10001] = 0x55;
        bus.ram[0x10002] = 0xAA;
        bus.ram[0x10003] = 0x55;
        // ------------------------------------------------

        println!("--- INICIO DEL DIAGNÓSTICO ---");

        let mut total_cycles = 0;
        let max_cycles = 500_000;

        while total_cycles < max_cycles {
            match cpu.step(&mut bus) {
                StepResult::Ok { cycles } => {
                    total_cycles += cycles as u64;

                    bus.cia_a.update(cycles as u32);

                    if bus.cia_a.timer_a_irq {
                        bus.request_interrupt(0x0008);
                        bus.cia_a.timer_a_irq = false;
                    }

                    if total_cycles % 28000 < cycles as u64 {
                        bus.vblank();
                    }

                    cpu.int_level = bus.get_interrupt_level() as u32;

                    // El Copper ahora correrá si la CPU o el reset lo habilitaron
                    if (bus.custom_regs[0x096 / 2] & 0x0280) == 0x0280 {
                        bus.run_copper();
                    }
                }
                StepResult::Stopped => break,
                _ => break,
            }
        }

        println!("--- ESTADO TRAS {} CICLOS ---", total_cycles);

        // 1. ¿A dónde apunta Denise?
        let bpl1_high = bus.custom_regs[0x0E0 / 2];
        let bpl1_low = bus.custom_regs[0x0E2 / 2];
        let bpl1_addr = ((bpl1_high as u32) << 16) | (bpl1_low as u32);

        println!("1. Denise BPL1PT apunta a: ${:08X}", bpl1_addr);

        if bpl1_addr == 0 {
            println!("   ⚠️ ERROR: Denise no sabe dónde mirar. El Copper no ha cargado los punteros.");
        } else if bpl1_addr as usize >= bus.ram.len() {
            println!("   ⚠️ ERROR: Denise apunta fuera de la Chip RAM.");
        } else {
            println!("2. Inspeccionando RAM en ${:08X}...", bpl1_addr);
            let byte1 = bus.ram[bpl1_addr as usize];
            let byte2 = bus.ram[bpl1_addr as usize + 1];
            let byte3 = bus.ram[bpl1_addr as usize + 2];
            let byte4 = bus.ram[bpl1_addr as usize + 3];

            println!("   Datos: {:02X} {:02X} {:02X} {:02X} ...", byte1, byte2, byte3, byte4);

            if byte1 == 0 && byte2 == 0 && byte3 == 0 && byte4 == 0 {
                println!("   ⚠️ ERROR CRÍTICO: La RAM está VACÍA (todo ceros).");
            } else {
                println!("   ✅ OK: Hay datos gráficos en la RAM.");
            }
        }

        // 3. Estado de BPLCON0
        let bplcon0 = bus.custom_regs[0x100 / 2];
        println!("3. BPLCON0: ${:04X}", bplcon0);
        let planes = (bplcon0 & 0x7000) >> 12;
        println!("   Planos activos: {}", planes);

        if planes == 0 {
            println!("   ⚠️ ERROR: 0 Planos activos. Denise está apagada.");
        } else {
            println!("   ✅ OK: Denise tiene {} planos configurados.", planes);
        }
    }

    #[test]
    fn test_cia_timer_precision() {
        let mut bus = Amiga500::new();

        // 1. Configurar Latch del Timer A a 100 ciclos ($0064)
        bus.write_byte(0xBFE401, 0x64);
        bus.write_byte(0xBFE501, 0x00);

        // 2. Arrancar y FORZAR CARGA (Registro CRA en $BFEE01)
        // Bit 0 = Start, Bit 4 = Load -> 0x11
        bus.write_byte(0xBFEE01, 0x11);

        // El contador interno de la CIA debería tener ahora el valor 100
        // Avanzamos 50 ciclos
        bus.cia_a.step(50);
        assert_eq!(bus.cia_a.timer_a, 50,
                   "El Timer A no descontó correctamente. Valor: {}",
                   bus.cia_a.timer_a);

        // Provocamos Underflow (50 - 60)
        bus.cia_a.step(60);

        // El bit 0 del ICR ($BFED01) debe estar a 1
        let icr = bus.read_byte(0xBFED01);
        assert!((icr & 0x01) != 0, "El ICR no registró el fin del Timer A");
    }

    #[test]
    fn test_cia_overlay_toggle() {
        let mut bus = Amiga500::new();

        // Al inicio, Overlay debe ser true
        assert!(bus.overlay, "El Overlay debe estar activo por defecto");

        // Escribir en PRA ($BFE001) para apagar Overlay
        // Kickstart real: Bit 0 = 0 desactiva overlay
        bus.write_byte(0xBFE001, 0x02); // bit 0 = 0

        assert!(!bus.overlay, "La CIA-A debería haber desactivado el Overlay");

        // Probar a encenderlo de nuevo (bit 0 = 1)
        bus.write_byte(0xBFE001, 0x01); // bit 0 = 1
        assert!(bus.overlay, "La CIA-A debería haber reactivado el Overlay");
    }

    #[test]
    fn test_hardware_overlay_ram_access() {
        let mut bus = Amiga500::new();

        // 1. Escribimos en RAM dirección 0 (oculta por Overlay)
        bus.ram[0] = 0xDE;
        bus.ram[1] = 0xAD;

        // Con Overlay=true, leer 0 devuelve la ROM (no DE AD)
        assert_ne!(bus.read_word(0x000000), 0xDEAD);

        // 2. Apagamos Overlay (Bit 0 de PRA en $BFE001 a '0')
        // Kickstart escribe 2 para desactivarlo
        bus.write_byte(0xBFE001, 0x02);

        // 3. Ahora deberíamos leer la RAM física
        assert_eq!(bus.read_word(0x000000), 0xDEAD);
    }

    #[test]
    fn test_kickstart_boot_readiness() {
        let mut bus = Amiga500::new();

        // 1. Verificación de VPOSR (Chipset ID)
        let vposr = bus.read_word(0xDFF004);
        assert_eq!(vposr & 0x7F00, 0, "Agnus debería identificarse como OCS ($00)");

        // 2. Verificación de JOY0DAT (Sin interferencia de periféricos)
        let joy0 = bus.read_word(0xDFF00A);
        assert_eq!(joy0, 0, "El puerto de mouse debería estar limpio al arranque");

        // 3. Verificación de que el Overlay se puede apagar efectivamente
        bus.write_byte(0xBFE001, 0x02); // Kickstart apaga Overlay
        assert!(!bus.overlay, "Fallo crítico: El Overlay no se desactivó");
    }
    #[test]
    fn test_interrupt_request_and_clear() {
        let mut bus = Amiga500::new();

        // 1. Habilitar el bit Maestro (14) y VBlank (5) en INTENA
        // $C020 = Set(1) | Master(1) | VBlank(1)
        bus.write_word(0xDFF09A, 0xC020);

        // 2. Simular que el hardware pide VBlank en INTREQ
        // $8020 = Set(1) | VBlank(1)
        bus.write_word(0xDFF09C, 0x8020);

        // 3. Verificar que el bus reporta Nivel 3 a la CPU
        assert_eq!(bus.get_interrupt_level(), 3, "El nivel de interrupción debería ser 3");

        // 4. Simular que el manejador de interrupción la limpia (Acknowledge)
        // $0020 = Clear(0) | VBlank(1)
        bus.write_word(0xDFF09C, 0x0020);

        // 5. Verificar que el nivel vuelve a 0
        assert_eq!(bus.get_interrupt_level(), 0, "La interrupción no se limpió correctamente");
    }

    #[test]
    fn test_interrupt_priority_arbitration() {
        let mut bus = Amiga500::new();

        // 1. Habilitar Maestro, VBlank (N3) y Puertos (N2) en INTENA
        // $C028 = Set | Master | VBlank | Ports
        bus.write_word(0xDFF09A, 0xC028);

        // 2. Pedir ambas en INTREQ
        bus.write_word(0xDFF09C, 0x8028);

        // 3. Debería ganar el nivel 3
        assert_eq!(bus.get_interrupt_level(), 3, "Debería ganar el nivel 3 (VBlank)");

        // 4. Limpiar nivel 3, debería quedar el 2
        bus.write_word(0xDFF09C, 0x0020);
        assert_eq!(bus.get_interrupt_level(), 2, "Tras limpiar VBlank, debería quedar nivel 2");
    }

    #[test]
    fn test_paula_read_registers() {
        let mut bus = Amiga500::new();

        // Escribimos en INTREQ vía Set/Clear
        bus.write_word(0xDFF09C, 0x8008); // Pedir Nivel 2

        // Leemos el registro de solo lectura INTREQR ($01E)
        let val = bus.read_word(0xDFF01E);
        assert!((val & 0x0008) != 0, "INTREQR debería mostrar el bit 3 activo");
    }

    // Fichero: src/tests.rs
    // Bloque 2: Tests exhaustivos de Interrupciones y Paula

    #[test]
    fn test_paula_interrupt_arbitration() {
        let mut bus = Amiga500::new();

        // 1. Habilitar Nivel 3 (VBlank) y Nivel 2 (CIA) en INTENA
        // Bit 14 (Master), Bit 5 (VBlank), Bit 3 (Ports) -> $C028
        bus.write_word(0xDFF09A, 0xC028);

        // 2. Pedir ambas simultáneamente en INTREQ ($8028)
        bus.write_word(0xDFF09C, 0x8028);

        // 3. El arbitraje de Paula debe devolver el nivel más alto (N3)
        assert_eq!(bus.get_interrupt_level(), 3, "Paula falló al priorizar VBlank sobre CIA");

        // 4. Si el sistema limpia el VBlank, Paula debe reportar el nivel 2 pendiente
        bus.write_word(0xDFF09C, 0x0020); // Clear bit 5
        assert_eq!(bus.get_interrupt_level(), 2, "Tras limpiar VBlank, Paula debería reportar Nivel 2");
    }

    #[test]
    fn test_paula_read_registers_integrity() {
        let mut bus = Amiga500::new();

        // 1. Pedir una interrupción de Copper (Bit 4)
        bus.write_word(0xDFF09C, 0x8010);

        // 2. Leer INTREQR ($DFF01E) - El bit debe estar ahí aunque no esté habilitado en INTENA
        let val = bus.read_word(0xDFF01E);
        assert!((val & 0x0010) != 0, "Paula no reportó la petición de interrupción en INTREQR");
    }

    #[test]
    fn test_cpu_interrupt_exception_vector() {
        use m68k::{CpuCore, CpuType, StepResult};
        // Asegúrate de importar Amiga500 correctamente según tu estructura de carpetas
        // use crate::amiga500::Amiga500;

        let mut bus = Amiga500::new();
        let mut cpu = CpuCore::new();
        cpu.set_cpu_type(CpuType::M68000);
        cpu.reset(&mut bus);

        // 1. CONFIGURACIÓN DEL STACK POINTER (CRÍTICO)
        // Usamos el método helper que vimos en tu cpu.rs línea 365
        // Sin esto, la CPU hace Doble Fault al intentar guardar el PC en la pila.
        cpu.set_sp(0x070000);

        // 2. Configurar vector de interrupción Nivel 3 (VBlank) en dirección $6C
        bus.overlay = false;
        bus.write_long(0x00006C, 0x00FC0000); // Dirección ficticia del handler

        // 3. Preparar Paula (Hardware)
        bus.write_word(0xDFF09A, 0xC020); // INTENA: Master + VBlank
        bus.write_word(0xDFF09C, 0x8020); // INTREQ: Set VBlank

        // 4. BAJAR MÁSCARA DE INTERRUPCIÓN (SR)
        // Usamos el método set_sr de la línea 592 de tu archivo.
        // 0x2000 = Supervisor Mode (Bit 13) ON, Interrupt Mask (Bits 8-10) = 0
        cpu.set_sr(0x2000);

        // 5. Inyectar el nivel de interrupción
        cpu.int_level = bus.get_interrupt_level() as u32;

        // 6. Ejecutar un paso
        // La CPU detectará la interrupción pendiente (Nivel 3 > Máscara 0)
        // y saltará al vector $6C.
        match cpu.step(&mut bus) {
            _ => {
                // Verificamos si el PC ha saltado al vector $FC0000
                assert_eq!(cpu.pc, 0x00FC0000,
                           "Fallo: La CPU no saltó a la interrupción. PC: ${:06X}, SR: ${:04X}",
                           cpu.pc, cpu.get_sr());
            }
        }
    }

    #[test]
    fn test_write_ram_under_overlay() {
        let mut bus = Amiga500::new();

        // 1. Activamos Overlay (Simulamos el arranque)
        bus.overlay = true;

        // 2. ESCRIBIR en 0x00 debe ir a la RAM "que hay debajo"
        bus.write_byte(0x000100, 0xAA);

        // 3. Desactivamos Overlay
        bus.overlay = false;

        // 4. Ahora la dirección 0x000100 apunta a la RAM. ¿Está nuestro valor?
        let val = bus.read_byte(0x000100);

        assert_eq!(val, 0xAA,
                   "FALLO CRÍTICO: Las escrituras en RAM se ignoran si el Overlay está activo.");
    }

    #[test]
    fn test_write_word_to_custom_with_overlay() {
        let mut bus = Amiga500::new();

        // Con overlay activo, las escrituras a custom chips deben funcionar
        bus.overlay = true;

        bus.write_word(0xDFF096, 0x8380); // SET bit 7 y 8

        // El bit 15 (SET/CLR) no se guarda, solo bits 0-14
        assert_eq!(bus.custom_regs[0x096 / 2], 0x0380,
                   "FALLO: Escritura a DMACON no funciona con overlay activo");
    }

    #[test]
    fn test_read_overlay_vs_ram() {
        let mut bus = Amiga500::new();

        // Escribir a RAM con overlay desactivado
        bus.overlay = false;
        bus.write_word(0x000000, 0xBEEF);

        // Con overlay activo, debe leer ROM (no RAM)
        bus.overlay = true;
        let rom_val = bus.read_word(0x000000);
        let expected_rom = ((bus.rom[0] as u16) << 8) | (bus.rom[1] as u16);

        assert_eq!(rom_val, expected_rom,
                   "FALLO: Con overlay=true debería leer ROM, no RAM");

        // Con overlay desactivado, debe leer RAM
        bus.overlay = false;
        let ram_val = bus.read_word(0x000000);

        assert_eq!(ram_val, 0xBEEF,
                   "FALLO: Con overlay=false debería leer RAM");
    }
}