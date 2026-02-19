// Rango de Direcciones,     Tamaño,      Función
// $000000 - $07FFFF,        512 KB,      Chip RAM (Memoria principal y video)
// $080000 - $1FFFFF,        1.5 MB,      Expansión de Chip RAM (Agnus 1MB/2MB)
// $200000 - $9FFFFF,        8 MB,        Fast RAM (Expansiones externas)
// $A00000 - $BEFFFF,        ~2 MB,       Reservado / Expansiones Zorro II
// $BFD000 - $BFEFFF,        8 KB,        "CIAs (Teclado, ratón, disquetera, reloj)"
// $C00000 - $D7FFFF,        1.5 MB,      "Pseudo-Fast RAM (La mítica de 512KB del ""trapdoor"")"
// $DFF000 - $DFFFFF,        4 KB,        "Custom Chips (Registros de Agnus, Denise, Paula)"
// $E00000 - $E7FFFF,        512 KB,      Reservado (Uso interno de Kickstart en algunos modelos)
// $F80000 - $FFFFFF,        512 KB,      Kickstart ROM (El sistema operativo)

// Rango de Direcciones,     Tamaño,      Función
// $000000 - $07FFFF,        512 KB,      Chip RAM
// $BFD000 - $BFEFFF,        8 KB,        CIAs
// $DFF000 - $DFFFFF,        4 KB,        Custom Chips
// $F80000 - $FFFFFF,        512 KB,      Kickstart ROM

use m68k::AddressBus;
use std::fs;
use crate::cia::Cia;
use crate::copper::Copper;
use crate::denise::Denise;
use crate::blitter::Blitter;

pub struct Amiga500 {
    pub ram: Vec<u8>,
    pub rom: Vec<u8>,
    pub custom_regs: [u16; 0x100],
    pub overlay: bool,
    pub v_cnt: u32,
    pub h_cnt: u32,
    pub copper: Copper,
    pub frame_buffer: Vec<u32>,
    pub denise: Denise,
    pub cia_a: Cia,
    pub cia_b: Cia,
    pub blitter: Blitter,
    pub color_table: [u16; 32],
    pub copper_is_executing: bool, // Evita reentrancia en COPJMP
    pub log_cpu_reads: bool, // Para debugging
    pub cpu_read_count: u32,
    pub mouse_button_left: bool, // Estado del botón izquierdo del ratón
}

impl Amiga500 {
    pub fn new() -> Self {
        let mut rom_data = fs::read("kick.rom").expect("No se pudo leer kick.rom");

        if rom_data.len() == 262144 {
            println!(" -> Kickstart de 256KB cargada y comprobado su tamaño");
            //let mut mirror = rom_data.clone();
            //rom_data.append(&mut mirror);
        }

        println!(" -> Tamaño de la ROM: {} bytes ({} KB)", rom_data.len(), rom_data.len() / 1024);
        println!(" -> Primeros bytes: {:02X} {:02X} {:02X} {:02X}",
                 rom_data[0], rom_data[1], rom_data[2], rom_data[3]);
        println!(" -> Últimos bytes: {:02X} {:02X} {:02X} {:02X}",
                 rom_data[rom_data.len() - 4], rom_data[rom_data.len() - 3],
                 rom_data[rom_data.len() - 2], rom_data[rom_data.len() - 1]);

        Amiga500 {
            ram: vec![0; 512 * 1024],
            rom: rom_data,
            custom_regs: [0; 0x100],
            overlay: true,
            v_cnt: 0,
            h_cnt: 0,
            copper: Copper::new(),
            frame_buffer: vec![0xFF000000u32; 320 * 256],
            denise: Denise::new(),
            cia_a: Cia::new(),
            cia_b: Cia::new(),
            blitter: Blitter::new(),
            color_table: [0; 32],
            copper_is_executing: false,
            log_cpu_reads: false,
            cpu_read_count: 0,
            mouse_button_left: false,
        }
    }

    // Maneja la escritura en registros con efectos secundarios (Side Effects)
    fn handle_custom_write(&mut self, reg: u32, val: u16) {
        let idx = (reg / 2) as usize;

        match reg {
            // --------------------------------------------------------
            // DMACON ($096) - DMA Control
            // --------------------------------------------------------
            0x096 => {
                // Bit 15 (SET/CLR):
                // 1 = Activar los bits indicados en 'val'
                // 0 = Desactivar los bits indicados en 'val'
                if (val & 0x8000) != 0 {
                    self.custom_regs[idx] |= val & 0x7FFF;
                } else {
                    self.custom_regs[idx] &= !(val & 0x7FFF);
                }
            }

            // --------------------------------------------------------
            // INTENA ($09A) - Interrupt Enable
            // --------------------------------------------------------
            0x09A => {
                if (val & 0x8000) != 0 {
                    self.custom_regs[idx] |= val & 0x7FFF;
                } else {
                    self.custom_regs[idx] &= !(val & 0x7FFF);
                }
                // SYNC: Copiar a la posición de lectura 0x01C
                self.custom_regs[0x01C / 2] = self.custom_regs[idx];
            }

            // --------------------------------------------------------
            // INTREQ ($09C) - Interrupt Request
            // La CPU escribe aquí para LIMPIAR (Ack) interrupciones (Bit 15 = 0)
            // O para FORZAR (Set) interrupciones de software (Bit 15 = 1)
            // --------------------------------------------------------
            0x09C => {
                let idx = 0x09C / 2;
                let old_val = self.custom_regs[idx];

                eprintln!("[INTREQ] Entrada: val=${:04X}, idx={}, old_val=${:04X}", val, idx, old_val);

                if (val & 0x8000) != 0 {
                    // SET bits
                    self.custom_regs[idx] |= val & 0x7FFF;
                    eprintln!("[INTREQ] SET: ${:04X} | ${:04X} = ${:04X}", old_val, val & 0x7FFF, self.custom_regs[idx]);
                } else {
                    // CLEAR bits (La CPU dice "ya he atendido esto, apágalo")
                    self.custom_regs[idx] &= !(val & 0x7FFF);
                    eprintln!("[INTREQ] CLEAR: ${:04X} &= !${:04X} (${:04X}) = ${:04X}",
                              old_val, val & 0x7FFF, !(val & 0x7FFF), self.custom_regs[idx]);
                }
                // SYNC: Copiar a la posición de lectura 0x01E
                self.custom_regs[0x01E / 2] = self.custom_regs[idx];

                eprintln!("[INTREQ] custom_regs[{}]=${:04X}, custom_regs[0x01E/2]=${:04X}",
                          idx, self.custom_regs[idx], self.custom_regs[0x01E / 2]);
                eprintln!("[INTREQ] Nivel después: {}", self.get_interrupt_level());
            }

            // --------------------------------------------------------
            // COPJMP1 ($088) - Forzar salto del Copper a COP1LC
            // --------------------------------------------------------
            0x088 => {
                let hi = self.custom_regs[0x080 / 2] as u32;
                let lo = self.custom_regs[0x082 / 2] as u32;
                let target = (hi << 16) | (lo & 0xFFFE);

                // ¡IMPORTANTE! Permitir saltos a RAM baja (Bug Frame 126)
                if target < 0x200000 {
                    self.copper.pc = target;
                    self.copper.enabled = true; // Strobe reactiva el Copper
                    self.copper.waiting = false;
                }
            }

            // --------------------------------------------------------
            // COPJMP2 ($08A) - Forzar salto del Copper a COP2LC
            // --------------------------------------------------------
            0x08A => {
                let hi = self.custom_regs[0x084 / 2] as u32;
                let lo = self.custom_regs[0x086 / 2] as u32;
                let target = (hi << 16) | (lo & 0xFFFE);

                if target < 0x200000 {
                    self.copper.pc = target;
                    self.copper.enabled = true;
                    self.copper.waiting = false;
                }
            }

            // --------------------------------------------------------
            // BLTSIZE ($058) - Inicia el Blitter
            // --------------------------------------------------------
            0x058 => {
                self.custom_regs[idx] = val;

                // Al escribir a BLTSIZE, se inicia el Blitter
                // Activar bit BBUSY (bit 14) en DMACONR ($002)
                self.custom_regs[0x002 / 2] |= 0x4000;

                // Implementación básica del Blitter para tests
                // BLTSIZE: bits 0-5 = ancho-1, bits 6-15 = alto-1
                let width = ((val & 0x3F) as usize) + 1;
                let height = (((val >> 6) & 0x3FF) as usize) + 1;

                // Leer punteros de fuente y destino
                let bltapt_h = self.custom_regs[0x050 / 2] as u32;
                let bltapt_l = self.custom_regs[0x052 / 2] as u32;
                let bltdpt_h = self.custom_regs[0x054 / 2] as u32;
                let bltdpt_l = self.custom_regs[0x056 / 2] as u32;

                let mut src = (bltapt_h << 16) | bltapt_l;
                let mut dst = (bltdpt_h << 16) | bltdpt_l;

                // Copia simple palabra por palabra
                for _y in 0..height {
                    for _x in 0..width {
                        let data = self.read_word(src);
                        self.write_word(dst, data);
                        src += 2;
                        dst += 2;
                    }
                }

                // NOTA: En un emulador real, BBUSY se desactivaría después de varios ciclos
                // Por ahora, lo dejamos activo para que los tests puedan verificarlo
                // El software debe limpiarlo o esperar a que termine
                // self.custom_regs[0x002 / 2] &= !0x4000;
            }

            // --------------------------------------------------------
            // COLOR00-COLOR31 ($180-$1BE) - Paleta de colores
            // --------------------------------------------------------
            0x180..=0x1BE => {
                self.custom_regs[idx] = val;
                // Actualizar color_table para que Denise lo use
                let color_idx = (reg - 0x180) / 2;
                if color_idx < 32 {
                    self.color_table[color_idx as usize] = val;
                    // LOG: Solo COLOR00 y COLOR01
                    if color_idx <= 1 {
                        static mut COLOR_COUNT: u32 = 0;
                        let count = unsafe {
                            COLOR_COUNT += 1;
                            COLOR_COUNT
                        };
                        if count <= 20 {
                            let source = if self.copper_is_executing {
                                "COPPER"
                            } else {
                                "CPU"
                            };
                            eprintln!("[COLOR WRITE #{}] {} → COLOR{:02} = ${:04X}",
                                      count, source, color_idx, val);
                        }
                    }
                }
            }

            // --------------------------------------------------------
            // Resto de registros: Escritura directa
            // --------------------------------------------------------
            _ => {
                // Para el resto, simplemente guardamos el valor.
                // Nota: Algunos registros son Read-Only, pero en emulación básica
                // no pasa nada por escribir en su "slot" de memoria.
                self.custom_regs[idx] = val;
            }
        }
    }

    // Función auxiliar para leer 16 bits de la zona de CIAs ($BFD000 - $BFEFFF)
    // El 68000 lee:
    // - Byte Alto (Bits 15-8) desde dirección PAR (CIA-B)
    // - Byte Bajo (Bits 7-0) desde dirección IMPAR (CIA-A)
    fn read_cia(&mut self, addr: u32) -> u16 {
        // Aprovechamos la lógica compleja que ya tienes en read_byte.
        // read_byte ya sabe que las dir pares son CIA-B y las impares CIA-A.
        let hi = self.read_byte(addr) as u16;
        let lo = self.read_byte(addr + 1) as u16;

        (hi << 8) | lo
    }

    // Función auxiliar para leer registros del hardware (16 bits)
    // Es vital para que la Kickstart lea el estado de las interrupciones y la posición del haz.
    // [EN src/amiga500.rs]

    fn read_custom_regs(&self, addr: u32) -> u16 {
        let reg = addr & 0x01FE;

        match reg {
            // --------------------------------------------------------
            // $002: DMACONR (Read) -> Leemos lo que hay en DMACON ($096)
            // --------------------------------------------------------
            0x002 => {
                // DMACONR combina:
                // - Bits 0-10: Estado de DMA (desde DMACON $096)
                // - Bit 14 (BBUSY): Estado del Blitter
                let dmacon = self.custom_regs[0x096 / 2] & 0x07FF;
                let bbusy = self.custom_regs[0x002 / 2] & 0x4000;
                dmacon | bbusy
            }

            // $004: VPOSR
            0x004 => 0x0000, // (Puedes mejorar esto con bits de chip type si quieres)

            // $006: VHPOSR (Posición del haz)
            0x006 => {
                let v = (self.v_cnt & 0xFF) as u16;
                let h = (self.h_cnt & 0xFF) as u16;
                (v << 8) | h
            }

            // $00A: JOY0DAT
            0x00A => self.custom_regs[0x00A / 2],

            // --------------------------------------------------------
            // $01C: INTENAR (Read) -> Leemos lo que hay en INTENA ($09A)
            // --------------------------------------------------------
            0x01C => self.custom_regs[0x09A / 2],

            // --------------------------------------------------------
            // $01E: INTREQR (Read) -> Leemos lo que hay en INTREQ ($09C)
            // --------------------------------------------------------
            0x01E => self.custom_regs[0x09C / 2],

            // Por defecto, leemos del índice que toque
            _ => self.custom_regs[(reg / 2) as usize],
        }
    }

    pub fn get_interrupt_level(&self) -> u8 {
        let intena = self.custom_regs[0x01C / 2];
        let intreq = self.custom_regs[0x01E / 2];

        if (intena & 0x4000) == 0 { return 0; }

        let active = intena & intreq;

        if (active & 0x2000) != 0 { return 6; }
        if (active & 0x1800) != 0 { return 5; }
        if (active & 0x0780) != 0 { return 4; }
        if (active & 0x0030) != 0 { return 3; }
        if (active & 0x0008) != 0 { return 2; }
        if (active & 0x0007) != 0 { return 1; }

        0
    }

    pub fn request_interrupt(&mut self, mask: u16) {
        // ANTES quizás escribías en el índice 0x01E/2 (15)
        // AHORA debes escribir en el índice 0x09C/2 (78) que es la "Verdad Única".

        // O simplemente usa la dirección de hardware correcta:
        let idx = 0x09C / 2;
        self.custom_regs[idx] |= mask;
    }

    pub fn run_copper(&mut self) {
        static mut CALL_COUNT: u64 = 0;

        let dmacon = self.custom_regs[0x096 / 2];
        // DMAEN (bit 9) Y COPEN (bit 7) deben estar activos
        if (dmacon & 0x0200) == 0 || (dmacon & 0x0080) == 0 {
            return;
        }
        if !self.copper.enabled { return; }

        // ACTIVAR FLAG DE REENTRANCIA
        self.copper_is_executing = true;

        if self.copper.waiting {
            let blitter_busy = (self.custom_regs[0x002 / 2] & 0x4000) != 0;
            let bfd = (self.copper.ir2 & 0x8000) != 0;
            let blitter_ok = bfd || !blitter_busy;

            let v_cur = (self.v_cnt & 0xFF) as u32;
            let h_cur = ((self.h_cnt >> 1) & 0x7F) as u32;

            let v_match = (v_cur & self.copper.wait_v_mask) == (self.copper.wait_v & self.copper.wait_v_mask);
            let v_greater = (v_cur & self.copper.wait_v_mask) > (self.copper.wait_v & self.copper.wait_v_mask);
            let h_ge = (h_cur & self.copper.wait_h_mask) >= (self.copper.wait_h & self.copper.wait_h_mask);

            if (v_greater || (v_match && h_ge)) && blitter_ok {
                self.copper.waiting = false;
            } else {
                return;
            }
        }

        // Copper puede leer de RAM o ROM (en zona overlay)
        let pc = self.copper.pc;
        let ir1 = self.read_chip_word(pc);
        let ir2 = self.read_chip_word(pc + 2);
        self.copper.ir1 = ir1;
        self.copper.ir2 = ir2;

        if (ir1 & 0x0001) == 0 {
            // MOVE - El copper solo puede escribir en registros $020-$1FE
            let reg = ir1 & 0x1FE;
            if reg >= 0x020 {
                self.write_word(0xDFF000 | reg as u32, ir2);
            }
            // IMPORTANTE: Si escribió a COPJMP1 ($088) o COPJMP2 ($08A),
            // handle_custom_write ya modificó self.copper.pc, así que NO incrementar
            if reg != 0x088 && reg != 0x08A {
                self.copper.pc += 4;
            }
        } else {
            // WAIT / SKIP
            if ir1 == 0xFFFF && ir2 == 0xFFFE {
                // END - desactivar Copper
                self.copper.enabled = false;
                self.copper_is_executing = false; // DESACTIVAR FLAG
                return;
            }

            let v_wait = ((ir1 >> 8) & 0xFF) as u32;
            let h_wait = ((ir1 >> 1) & 0x7F) as u32;
            let v_mask = ((ir2 >> 8) & 0x7F) as u32;
            let h_mask = ((ir2 >> 1) & 0x7F) as u32;
            let bfd = (ir2 & 0x8000) != 0;
            let is_skip = (ir2 & 0x0001) != 0;

            let v_cur = (self.v_cnt & 0xFF) as u32;
            let h_cur = ((self.h_cnt >> 1) & 0x7F) as u32;

            let v_match = (v_cur & v_mask) == (v_wait & v_mask);
            let v_greater = (v_cur & v_mask) > (v_wait & v_mask);
            let h_ge = (h_cur & h_mask) >= (h_wait & h_mask);
            let condition_met = v_greater || (v_match && h_ge);

            if is_skip {
                self.copper.pc += if condition_met { 8 } else { 4 };
            } else {
                self.copper.wait_v = v_wait;
                self.copper.wait_h = h_wait;
                self.copper.wait_v_mask = v_mask;
                self.copper.wait_h_mask = h_mask;

                let blitter_busy = (self.custom_regs[0x002 / 2] & 0x4000) != 0;
                let blitter_ok = bfd || !blitter_busy;

                self.copper.pc += 4;
                if !condition_met || !blitter_ok {
                    self.copper.waiting = true;
                }
            }
        }

        // DESACTIVAR FLAG AL SALIR
        self.copper_is_executing = false;
    }

    // Leer palabra desde zona Chip RAM (para el Copper)
    fn read_chip_word(&mut self, addr: u32) -> u16 {
        self.read_word(addr)
    }

    pub fn vblank(&mut self) {
        // 1. Avisar a la CPU (Nivel 3 - VBLANK)
        // Usamos el método helper para asegurar consistencia
        self.request_interrupt(0x0020);

        // 2. Gestión del DMA del Copper
        let dmacon = self.custom_regs[0x096 / 2];
        let dma_master = (dmacon & 0x0200) != 0;
        let copper_en = (dmacon & 0x0080) != 0;

        if dma_master && copper_en {
            let hi = self.custom_regs[0x080 / 2] as u32;
            let lo = self.custom_regs[0x082 / 2] as u32;
            let jump_addr = (hi << 16) | (lo & 0xFFFE);

            // CORRECTO: Permitimos direcciones bajas (RAM)
            if jump_addr < 0x200000 {
                self.copper.pc = jump_addr;
                self.copper.waiting = false;

                // CRÍTICO: Si el Copper estaba "dormido" o "muerto", el VBLANK lo revive.
                // En hardware real, el VBlank siempre recarga el PC del Copper.
                self.copper.enabled = true;
            }
        }
    }

    // Renderizar un frame completo usando Denise + paleta
    pub fn render_frame(&mut self) {
        // Renderizamos líneas visibles (PAL: 44..300 aprox.)
        for line in 0..256u32 {
            let v = line + 44; // Offset al área visible PAL
            for x in 0..320u32 {
                let pixel_idx = (line * 320 + x) as usize;

                // Verificar si Denise está en ventana visible
                if self.denise.is_visible(x, v) {
                    // CORRECCIÓN: Pasamos &self.ram directamente, SIN .clone()
                    let color_idx = self.denise.get_combined_color(&self.ram, x, v);
                    let amiga_color = self.color_table[color_idx as usize & 0x1F];
                    self.frame_buffer[pixel_idx] = amigacolor_to_u32(amiga_color);
                } else {
                    // Fuera de ventana: color de fondo (COLOR00)
                    let amiga_color = self.color_table[0];
                    self.frame_buffer[pixel_idx] = amigacolor_to_u32(amiga_color);
                }
            }
        }
    }
}

fn amigacolor_to_u32(c: u16) -> u32 {
    let r = ((c >> 8) & 0xF) as u32;
    let g = ((c >> 4) & 0xF) as u32;
    let b = (c & 0xF) as u32;
    // Expandir de 4 bits a 8 bits
    let r = (r << 4) | r;
    let g = (g << 4) | g;
    let b = (b << 4) | b;
    0xFF000000 | (r << 16) | (g << 8) | b
}

impl AddressBus for Amiga500 {
    fn read_byte(&mut self, addr: u32) -> u8 {
        let addr = addr & 0xFFFFFF; // Máscara de 24 bits

        match addr {
            // ------------------------------------------------------------
            // 1. RAM y OVERLAY ($000000 - $1FFFFF)
            // ------------------------------------------------------------
            0x000000..=0x1FFFFF => {
                // Si el Overlay está ACTIVO y es dirección baja -> Leemos ROM
                if self.overlay && addr < 0x080000 {
                    let rom_len = self.rom.len();
                    if rom_len > 0 {
                        self.rom[addr as usize % rom_len]
                    } else {
                        0
                    }
                } else {
                    // Si NO hay Overlay (o es RAM alta) -> Leemos Chip RAM
                    let ram_len = self.ram.len();
                    if ram_len > 0 {
                        self.ram[addr as usize % ram_len]
                    } else {
                        0
                    }
                }
            }

            // ------------------------------------------------------------
            // 2. CIA-A (Impares) y CIA-B (Pares)
            // ------------------------------------------------------------
            // CIA-A ($BFE001...) - Direcciones IMPARES
            0xBFE000..=0xBFEFFF => {
                if (addr & 1) != 0 {
                    let reg = ((addr >> 8) & 0xF) as u32;
                    self.cia_a.read_register(reg)
                } else {
                    0xFF // Byte fantasma en dirección par
                }
            }

            // CIA-B ($BFD000...) - Direcciones PARES
            0xBFD000..=0xBFDFFF => {
                if (addr & 1) == 0 {
                    let reg = ((addr >> 8) & 0xF) as u32;
                    self.cia_b.read_register(reg)
                } else {
                    0xFF // Byte fantasma en dirección impar
                }
            }

            // ------------------------------------------------------------
            // 3. REGISTROS CUSTOM ($DFF000) - ¡FALTABA ESTO!
            // ------------------------------------------------------------
            0xDFF000..=0xDFFFFF => {
                // Los registros son de 16 bits. Leemos la palabra entera y
                // devolvemos la parte Alta o Baja según la dirección.
                let val = self.read_custom_regs(addr & 0xFFFFFFFE);
                if (addr & 1) == 0 {
                    (val >> 8) as u8 // Byte Alto (Dirección Par)
                } else {
                    (val & 0xFF) as u8 // Byte Bajo (Dirección Impar)
                }
            }

            // ------------------------------------------------------------
            // 4. KICKSTART ROM FÍSICA ($F80000...)
            // ------------------------------------------------------------
            0xF80000..=0xFFFFFF => {
                let rom_len = self.rom.len();
                if rom_len > 0 {
                    let offset = (addr - 0xF80000) as usize;
                    self.rom[offset % rom_len]
                } else {
                    0
                }
            }

            // Por defecto (Open Bus)
            _ => 0xFF,
        }
    }

    // [EN src/amiga500.rs]

    fn read_word(&mut self, addr: u32) -> u16 {
        let addr = addr & 0xFFFFFF;

        // LOG: Ver lecturas de custom chips
        static mut READ_COUNT: u32 = 0;
        let count = unsafe {
            READ_COUNT += 1;
            READ_COUNT
        };
        if addr >= 0xDFF000 && addr <= 0xDFFFFF && count <= 50 {
            eprintln!("[READ #{:02}] addr=${:06X}", count, addr);
        }

        match addr {
            // ------------------------------------------------------------
            // 1. RAM y OVERLAY ($000000 - $1FFFFF)
            // ------------------------------------------------------------
            0x000000..=0x1FFFFF => {
                // Si Overlay ACTIVO y dirección baja -> ROM
                if self.overlay && addr < 0x080000 {
                    let rom_len = self.rom.len();
                    if rom_len > 0 {
                        let offset = (addr as usize) % rom_len;
                        let hi = self.rom[offset];
                        let lo = self.rom[offset + 1];
                        return ((hi as u16) << 8) | (lo as u16);
                    }
                    return 0;
                }

                // Si Overlay INACTIVO (o RAM alta) -> RAM
                // ¡ESTA ES LA CLAVE QUE FALTABA!
                let ram_len = self.ram.len();
                let idx = (addr as usize) % ram_len;
                let hi = self.ram[idx];
                let lo = self.ram[idx + 1];
                ((hi as u16) << 8) | (lo as u16)
            }

            // ------------------------------------------------------------
            // 2. CIAs (Usamos la función auxiliar read_cia)
            // ------------------------------------------------------------
            0xBFD000..=0xBFEFFF => self.read_cia(addr),

            // ------------------------------------------------------------
            // 3. REGISTROS CUSTOM ($DFFxxx) (Usamos read_custom_regs)
            // ------------------------------------------------------------
            0xDFF000..=0xDFFFFF => self.read_custom_regs(addr),

            // ------------------------------------------------------------
            // 4. ROM FÍSICA ($F80000...)
            // ------------------------------------------------------------
            0xF80000..=0xFFFFFF => {
                let rom_len = self.rom.len();
                if rom_len > 0 {
                    let offset = (addr - 0xF80000) as usize % rom_len;
                    let hi = self.rom[offset];
                    let lo = self.rom[offset + 1];
                    ((hi as u16) << 8) | (lo as u16)
                } else {
                    0
                }
            }

            // Por defecto
            _ => 0xFFFF,
        }
    }

    fn write_byte(&mut self, addr: u32, val: u8) {
        let addr = addr & 0xFFFFFF;

        match addr {
            // ------------------------------------------------------------
            // 1. RAM y OVERLAY ($000000 - $1FFFFF)
            // ------------------------------------------------------------
            // Escribimos SIEMPRE en RAM, haya Overlay o no.
            // Esto permite que el test de memoria de la Kickstart (CLR.B) funcione.
            0x000000..=0x1FFFFF => {
                let ram_len = self.ram.len();
                if ram_len > 0 {
                    self.ram[addr as usize % ram_len] = val;
                }
            }

            // ------------------------------------------------------------
            // 2. CIA-A (Impar) - ¡AQUÍ FALTABA LA LÓGICA!
            // ------------------------------------------------------------
            0xBFE000..=0xBFEFFF => {
                // CIA A (Impar) - Escribir en byte bajo del bus de datos
                if (addr & 1) != 0 {
                    let reg = ((addr >> 8) & 0xF) as u32;
                    self.cia_a.write_register(reg, val);

                    // ---> CONTROL DEL OVERLAY <---
                    if reg == 0 {
                        // IMPORTANTE: La lógica real del Kickstart:
                        // - Escribe $02 (bit 0=0) para DESACTIVAR overlay
                        // - Escribe $03 (bit 0=1) para ACTIVAR overlay
                        let ovl_bit = (val & 1) != 0;

                        // Lógica según comportamiento real del Kickstart
                        if !ovl_bit && self.overlay {
                            // Bit 0 = 0 → Desactivar overlay (Kickstart escribe $02)
                            eprintln!("[SYSTEM] Overlay desactivado (CIA-A PRA=$02).");
                            self.overlay = false;
                        } else if ovl_bit && !self.overlay {
                            // Bit 0 = 1 → Reactivar overlay
                            eprintln!("[SYSTEM] Overlay reactivado (CIA-A PRA bit 0=1).");
                            self.overlay = true;
                        }
                    }
                }
            }

            // ------------------------------------------------------------
            // 3. CIA-B (Par)
            // ------------------------------------------------------------
            0xBFD000..=0xBFDFFF => {
                // CIA B (Par) - Escribir en byte alto del bus de datos
                if (addr & 1) == 0 {
                    let reg = ((addr >> 8) & 0xF) as u32;
                    self.cia_b.write_register(reg, val);
                }
            }

            // ------------------------------------------------------------
            // 4. REGISTROS CUSTOM
            // ------------------------------------------------------------
            0xDFF000..=0xDFFFFF => {
                // Ignoramos escrituras de 8 bits a registros de hardware
                // para evitar comportamientos indefinidos por ahora.
            }

            // ROM: Read Only
            0xF80000..=0xFFFFFF => {}

            _ => {}
        }
    }

    // Esta función debe ser el ESPEJO EXACTO de read_word en cuanto a lógica de RAM
    fn write_word(&mut self, addr: u32, val: u16) {
        let addr = addr & 0xFFFFFF;

        // LOG: Contar TODAS las escrituras (DESACTIVADO para producción)
        // static mut TOTAL_WRITES: u32 = 0;
        // let total = unsafe {
        //     TOTAL_WRITES += 1;
        //     TOTAL_WRITES
        // };
        // if total <= 50 {
        //     eprintln!("[WRITE #{:02}] Addr=${:06X} Val=${:04X}", total, addr, val);
        // }

        match addr {
            // --------------------------------------------------------
            // 1. RAM y OVERLAY ($000000 - $1FFFFF)
            // --------------------------------------------------------
            0x000000..=0x1FFFFF => {
                // ¡IMPORTANTE! Escribimos SIEMPRE en RAM.
                // Da igual si self.overlay es true o false.
                // La escritura "atraviesa" el Overlay y cae en la RAM de fondo.

                let ram_len = self.ram.len();
                // Usamos el mismo cálculo de índice que en read_word
                let idx = (addr as usize) % ram_len;

                // Big Endian Write (Alto primero, Bajo después)
                self.ram[idx] = (val >> 8) as u8;
                self.ram[idx + 1] = (val & 0xFF) as u8;
            }

            // --------------------------------------------------------
            // 2. CIAs ($BFD000 - $BFEFFF)
            // --------------------------------------------------------
            // Escribir 16 bits en zona CIA es raro, pero el 68000 lo permite.
            // Reparte los bytes: Alto -> CIA-B (Par), Bajo -> CIA-A (Impar)
            0xBFD000..=0xBFEFFF => {
                self.write_byte(addr, (val >> 8) as u8);
                self.write_byte(addr + 1, (val & 0xFF) as u8);
            }

            // --------------------------------------------------------
            // 3. REGISTROS CUSTOM ($DFFxxx)
            // --------------------------------------------------------
            0xDFF000..=0xDFFFFF => {
                let reg = addr & 0x01FE;

                // NO escribir directamente para registros con lógica SET/CLEAR
                // Estos registros se manejan en handle_custom_write
                match reg {
                    0x096 | 0x09A | 0x09C => {
                        // DMACON, INTENA, INTREQ - NO escribir, lo hace handle_custom_write
                    }
                    _ => {
                        // Resto de registros: escritura directa
                        self.custom_regs[(reg / 2) as usize] = val;
                    }
                }

                // LOG TEMPORAL: Ver si se escriben registros custom (DESACTIVADO)
                // static mut WRITE_COUNT: u32 = 0;
                // let count = unsafe {
                //     WRITE_COUNT += 1;
                //     WRITE_COUNT
                // };
                // if count <= 10 {
                //     eprintln!("[CUSTOM WRITE #{}] Reg=${:03X} Val=${:04X}", count, reg, val);
                // }

                // Aquí deberías tener tu lógica de efectos laterales (Side Effects)
                // Por ejemplo, si escriben en DMACON, actualizar self.dma_con, etc.
                self.handle_custom_write(reg, val);
            }

            // ROM: Ignorar escrituras
            0xF80000..=0xFFFFFF => { /* Read Only */ }

            _ => { /* Basura */ }
        }
    }

    fn write_long(&mut self, addr: u32, val: u32) {
        self.write_word(addr, (val >> 16) as u16);
        self.write_word(addr + 2, val as u16);
    }

    fn read_long(&mut self, addr: u32) -> u32 {
        let hi = self.read_word(addr) as u32;
        let lo = self.read_word(addr + 2) as u32;
        (hi << 16) | lo
    }
}
