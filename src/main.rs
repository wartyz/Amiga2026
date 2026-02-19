mod amiga500;
mod copper;
mod denise;
mod cia;
mod disassembler;
mod blitter;
mod tests;

use m68k::{CpuCore, CpuType, StepResult, AddressBus};
use crate::amiga500::Amiga500;
use minifb::{Window, WindowOptions, Key};
use std::time::Instant;

fn main() {
    // 1. Inicialización del Hardware
    let mut bus = Amiga500::new();
    let mut cpu = CpuCore::new();
    cpu.set_cpu_type(CpuType::M68000);
    cpu.reset(&mut bus);

    // 2. Configuración de la Ventana (320x256 escalado)
    let mut window = Window::new(
        "Amiga 500 Emulator - Trayectoria a la Mano",
        320, 256,
        WindowOptions {
            resize: false,
            scale: minifb::Scale::X2,
            ..WindowOptions::default()
        },
    ).unwrap_or_else(|e| panic!("{}", e));

    window.set_target_fps(50); // Frecuencia PAL

    let mut frame_count = 0u32;
    let mut total_cycles = 0u64;
    let mut overlay_was_active = true;
    let mut mouse_button_pressed = false;

    println!("[SISTEMA] CPU Reset finalizado. Iniciando ejecución...");

    // DIAGNÓSTICO: Verificar que la ROM tiene código válido
    let reset_ssp = bus.read_long(0x000000); // Stack pointer
    let reset_pc = bus.read_long(0x000004);  // Program counter inicial
    println!("[ROM CHECK] Reset SSP: ${:08X}", reset_ssp);
    println!("[ROM CHECK] Reset PC:  ${:08X}", reset_pc);
    println!("[ROM CHECK] Instrucción en PC: ${:04X} ${:04X}",
             bus.read_word(reset_pc),
             bus.read_word(reset_pc + 2));

    println!("[INPUT] Presiona el botón izquierdo del ratón o ESPACIO para simular input");

    while window.is_open() && !window.is_key_down(Key::Escape) {
        // Detectar input del usuario
        let user_input = window.get_mouse_down(minifb::MouseButton::Left) ||
            window.is_key_down(Key::Space) ||
            window.is_key_down(Key::Enter);

        if user_input && !mouse_button_pressed {
            mouse_button_pressed = true;
            bus.mouse_button_left = true;
            println!("[INPUT] ¡Botón del ratón/tecla detectado! Simulando presión...");
        } else if !user_input && mouse_button_pressed {
            mouse_button_pressed = false;
            bus.mouse_button_left = false;
            println!("[INPUT] Botón liberado");
        }

        // PAL: 313 líneas × 227 ciclos CPU = 71,051 ciclos por frame
        let cycles_per_frame: u32 = 313 * 227;
        let mut cycles_done = 0u32;
        let mut step_count = 0u32;
        let frame_start = Instant::now();

        while cycles_done < cycles_per_frame {
            // TIMEOUT: 5 segundos por frame
            if frame_start.elapsed().as_secs() >= 5 {
                eprintln!("\n[TIMEOUT] Frame {} tomó >5s ({} steps, {} ciclos)",
                          frame_count, step_count, cycles_done);
                break;
            }

            step_count += 1;

            if step_count > 50_000 {
                eprintln!("\n[TIMEOUT] Frame {}: {} steps, {} ciclos - forzando avance",
                          frame_count, step_count, cycles_done);
                break;
            }

            match cpu.step(&mut bus) {
                StepResult::Ok { cycles } => {
                    let c = cycles as u32;
                    cycles_done += c;
                    total_cycles += c as u64;

                    // A) Tick de las CIAs (Relojes de sistema)
                    bus.cia_a.step(c);
                    bus.cia_b.step(c);

                    // --- NUEVO BLOQUE: CONEXIÓN DE INTERRUPCIONES ---
                    // Si la CIA A genera una interrupción (Timer A/B, Teclado, etc.)
                    // avisamos a Paula marcando el Bit 3 (Ports) en INTREQ.
                    if bus.cia_a.timer_a_irq || bus.cia_a.timer_b_irq {
                        // Nivel 2 (Ports/CIA A)
                        bus.request_interrupt(0x0008);
                        // Nota: En hardware real la línea se mantiene baja.
                        // Aquí asumimos que el handler de la CPU limpiará el flag en la CIA.
                    }

                    // Si la CIA B genera una interrupción
                    if bus.cia_b.timer_a_irq || bus.cia_b.timer_b_irq {
                        // Nivel 6 (Extern/CIA B)
                        bus.request_interrupt(0x2000);
                    }
                    // ------------------------------------------------

                    // B) Gestión de Haz de Video y Copper
                    bus.h_cnt += c;
                    if bus.h_cnt >= 227 {
                        bus.h_cnt -= 227;
                        bus.v_cnt += 1;

                        // El Copper corre en ciclos libres
                        // Ejecutar múltiples veces por línea para responsividad
                        if (bus.custom_regs[0x096 / 2] & 0x0080) != 0 {
                            for i in 0..16 {
                                bus.run_copper();
                                // SEGURIDAD: Si el Copper se desactiva, no seguir ejecutando
                                if !bus.copper.enabled {
                                    // Solo log la primera vez en este frame
                                    // static mut LAST_DISABLED_FRAME: u32 = 0;
                                    // unsafe {
                                    //     if frame_count != LAST_DISABLED_FRAME {
                                    //         eprintln!("[DEBUG] Frame {}: Copper desactivado en iteración {}", frame_count, i);
                                    //         LAST_DISABLED_FRAME = frame_count;
                                    //     }
                                    // }
                                    break;
                                }
                            }
                        }

                        if bus.v_cnt == 313 {
                            // --- FIN DE FRAME (VBlank) ---
                            bus.v_cnt = 0;
                            frame_count += 1;

                            bus.render_frame();
                            bus.vblank();

                            // Log simple de progreso
                            // if frame_count % 10 == 0 || frame_count >= 125 {
                            //     eprintln!("[FRAME {}] Copper: PC=${:06X} enabled={}",
                            //               frame_count, bus.copper.pc, bus.copper.enabled);
                            // }

                            // ── BLOQUE DE DIAGNÓSTICO ESTRATÉGICO ────────
                            if frame_count == 1 || frame_count == 2 || frame_count == 3 ||
                                frame_count == 4 || frame_count == 5 || frame_count == 6 ||
                                frame_count == 7 || frame_count == 8 || frame_count == 9 ||
                                frame_count == 10 || frame_count == 25 || frame_count == 50 ||
                                frame_count == 75 || frame_count == 100 || frame_count == 101 ||
                                frame_count == 102 || frame_count == 103 || frame_count == 105 ||
                                frame_count == 110 || frame_count == 125 || frame_count == 126 ||
                                frame_count == 127 || frame_count == 150 || frame_count == 200 {
                                eprintln!("[FRAME] Inicio del diagnóstico del frame {}", frame_count);
                                monitor_system_state(&bus, frame_count, total_cycles, &mut overlay_was_active);
                            }

                            // Log cada 50 frames
                            if frame_count % 50 == 0 {
                                let bplcon0 = bus.denise.bpl_con0;
                                let bpl1pt = bus.denise.bpl_ptr[0];
                                eprintln!("[PROGRESS] Frame {}: BPLCON0=${:04X} BPL1PT=${:06X} Copper PC=${:06X}",
                                          frame_count, bplcon0, bpl1pt, bus.copper.pc);
                            }

                            // DIAGNÓSTICO: ¿Se están escribiendo registros custom?
                            if frame_count <= 5 {
                                eprintln!("[FRAME {}] DMACON=${:04X} INTENA=${:04X} Overlay={} cycles={}",
                                          frame_count,
                                          bus.custom_regs[0x096 / 2],
                                          bus.custom_regs[0x01C / 2],
                                          bus.overlay,
                                          cycles_done);
                            }
                        }
                    }

                    // C) Sincronización de Interrupciones Agnus/Paula -> CPU
                    cpu.int_level = bus.get_interrupt_level() as u32;

                    /*// --- INSERTAR ESTE BLOQUE DE DIAGNÓSTICO ---
                    //if frame_count == 126 && step_count == 1 {
                    if frame_count == 126 {
                        println!("\n🔍 --- INSPECCIÓN FORENSE FRAME 126 ---");

                        // 1. Estado de la CPU
                        println!("CPU PC: ${:06X}  SR: ${:04X}", cpu.pc, cpu.get_sr());

                        // 2. ¿Hay vectores en la RAM baja? (Debería haber datos, NO ceros)
                        let v0 = bus.read_long(0x00); // Stack Pointer inicial
                        let v1 = bus.read_long(0x04); // Reset Vector
                        let v2 = bus.read_long(0x68); // Vector Interrupción Nivel 2 (CIA)

                        println!("RAM[$00]: ${:08X} (SSP)", v0);
                        println!("RAM[$04]: ${:08X} (Reset PC)", v1);
                        println!("RAM[$68]: ${:08X} (Int Level 2 Vector)", v2);

                        if v2 == 0 {
                            println!("🚨 DIAGNÓSTICO: ¡LA CPU NO TIENE VECTOR DE INTERRUPCIÓN!");
                            println!("   Al llegar la interrupción de la CIA, la CPU lee 0 y salta al vacío.");
                            println!("   Solución: Revisar si write_byte/word funciona cuando Overlay=true.");
                        } else {
                            println!("✅ Los vectores parecen correctos. El problema es otro.");
                        }
                        println!("------------------------------------------\n");
                    }*/
                    // -------------------------------------------
                }
                StepResult::Stopped => {
                    eprintln!("\n[ALERTA] CPU en estado HALT en frame {} tras {} ciclos.", frame_count, total_cycles);
                    eprintln!("  Esto es ANORMAL - el Kickstart no debería detener la CPU.");
                    eprintln!("  Forzando avance de frame...");
                    break; // Salir del bucle de frame pero continuar emulación
                }
                _ => break,
            }
        }

        // DIAGNÓSTICO: Ver cuántos ciclos ejecutó cada frame
        if frame_count <= 10 {
            eprintln!("[FRAME {}] Ciclos ejecutados: {}/{} steps={}",
                      frame_count, cycles_done, cycles_per_frame, step_count);
        }

        // Actualizar ventana con el buffer de Denise
        window.update_with_buffer(&bus.frame_buffer, 320, 256).unwrap();
    }
}

/// Monitoriza los hitos críticos necesarios para ver la "Mano"
fn monitor_system_state(bus: &Amiga500, frame: u32, cycles: u64, overlay_active: &mut bool) {
    let num_planes = (bus.denise.bpl_con0 >> 12) & 7;
    let dmacon = bus.custom_regs[0x096 / 2];
    let cop1lc = ((bus.custom_regs[0x080 / 2] as u32) << 16) | (bus.custom_regs[0x082 / 2] as u32);
    let cop2lc = ((bus.custom_regs[0x084 / 2] as u32) << 16) | (bus.custom_regs[0x086 / 2] as u32);

    // Detectar el momento exacto en que la Kickstart libera la RAM
    if *overlay_active && !bus.overlay {
        println!("\n[!!!] HIT: ¡OVERLAY DESACTIVADO!");
        println!("      La CPU ha pasado el checksum y ahora usa la RAM en $0.");
        *overlay_active = false;
    }

    println!("── Frame {:>4} ──────────────────────────────────", frame);
    println!("  COP1LC:  ${:06X}  COP2LC: ${:06X}", cop1lc, cop2lc);
    println!("  Cop PC:  ${:06X}  enabled={}  waiting={}",
             bus.copper.pc, bus.copper.enabled, bus.copper.waiting);
    println!("  DMACON:  ${:04X}  INTENA: ${:04X}",
             dmacon, bus.custom_regs[0x01C / 2]);
    println!("  BPLCON0: ${:04X}  ({} planos)  BPL1PT: ${:06X}",
             bus.denise.bpl_con0, num_planes, bus.denise.bpl_ptr[0]);
    println!("  COLOR00: ${:04X}  COLOR01: ${:04X}",
             bus.color_table[0], bus.color_table[1]);
    println!("  Overlay: {}  CIA-A PRA: ${:02X}",
             bus.overlay, bus.cia_a.pra);

    // Mostrar primeras instrucciones de la lista Copper desde COP1LC
    if cop1lc >= 0x002000 && cop1lc < 0x070000 {
        println!("  [Lista Copper @ COP1LC ${:06X}]:", cop1lc);
        let base = cop1lc as usize;
        for i in 0..32 {
            let offset = i * 4;
            if base + offset + 3 < bus.ram.len() {
                let w1 = ((bus.ram[base + offset] as u16) << 8) | (bus.ram[base + offset + 1] as u16);
                let w2 = ((bus.ram[base + offset + 2] as u16) << 8) | (bus.ram[base + offset + 3] as u16);
                let inst_type = if (w1 & 1) == 0 {
                    let reg = w1 & 0x1FE;
                    format!("[MOVE ${:03X}]", reg)
                } else if w1 == 0xFFFF && w2 == 0xFFFE {
                    "[END]".to_string()
                } else {
                    "[WAIT]".to_string()
                };
                println!("    +{:02X}: {:04X} {:04X}  {}", offset, w1, w2, inst_type);
                if w1 == 0xFFFF && w2 == 0xFFFE { break; }
            }
        }
    }

    // Mostrar también COP2LC si es diferente y válido
    if cop2lc >= 0x002000 && cop2lc < 0x070000 && cop2lc != cop1lc {
        println!("  [Lista Copper @ COP2LC ${:06X}]:", cop2lc);
        let base = cop2lc as usize;
        for i in 0..32 {
            let offset = i * 4;
            if base + offset + 3 < bus.ram.len() {
                let w1 = ((bus.ram[base + offset] as u16) << 8) | (bus.ram[base + offset + 1] as u16);
                let w2 = ((bus.ram[base + offset + 2] as u16) << 8) | (bus.ram[base + offset + 3] as u16);
                let inst_type = if (w1 & 1) == 0 {
                    let reg = w1 & 0x1FE;
                    format!("[MOVE ${:03X}]", reg)
                } else if w1 == 0xFFFF && w2 == 0xFFFE {
                    "[END]".to_string()
                } else {
                    "[WAIT]".to_string()
                };
                println!("    +{:02X}: {:04X} {:04X}  {}", offset, w1, w2, inst_type);
                if w1 == 0xFFFF && w2 == 0xFFFE { break; }
            }
        }
    }

    // Mostrar estado interno del Copper E INSTRUCCIONES EN PC ACTUAL
    if bus.copper.enabled {
        println!("  [Debug Copper] PC=${:06X} IR1=${:04X} IR2=${:04X} waiting={}",
                 bus.copper.pc, bus.copper.ir1, bus.copper.ir2, bus.copper.waiting);

        // Mostrar instrucciones desde el PC actual (diferente de COP1LC si el Copper está ejecutando)
        let pc = bus.copper.pc as usize;
        if pc >= 0x002000 && pc < 0x070000 && pc != cop1lc as usize {
            println!("  [Copper ejecutando desde PC ${:06X}]:", pc);
            for i in 0..4 {
                let offset = i * 4;
                if pc + offset + 3 < bus.ram.len() {
                    let w1 = ((bus.ram[pc + offset] as u16) << 8) | (bus.ram[pc + offset + 1] as u16);
                    let w2 = ((bus.ram[pc + offset + 2] as u16) << 8) | (bus.ram[pc + offset + 3] as u16);
                    let inst_type = if (w1 & 1) == 0 {
                        format!("[MOVE ${:03X}]", w1 & 0x1FE)
                    } else {
                        "[WAIT]".to_string()
                    };
                    let marker = if offset == 0 { "→" } else { " " };
                    println!("    {} +{:02X}: {:04X} {:04X}  {}", marker, offset, w1, w2, inst_type);
                }
            }
        }
    }
}
