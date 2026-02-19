// La Kickstart usa este chip para:
//   - El Timer: Mide el tiempo para saber cuánto duran los colores de los tests.
//   - El Overlay: Es la CIA la que suele recibir la orden de desactivar el espejado de la ROM y dejar paso a la RAM.
//   - Disquetera: Controla los motores de la unidad de disco.

// src/cia.rs

pub struct Cia {
    // Registros internos
    pub pra: u8,
    pub prb: u8,
    pub ddra: u8,
    pub ddrb: u8,

    // --- TEMPORIZADORES (Timers) ---
    pub timer_a: u16,      // Valor actual
    pub timer_a_latch: u16, // Valor de recarga
    pub timer_a_running: bool,
    pub timer_a_irq: bool, // Bandera de interrupción

    pub timer_b: u16,
    pub timer_b_latch: u16,
    pub timer_b_running: bool,
    pub timer_b_irq: bool,

    // Registro de Control de Interrupciones (ICR)
    pub icr: u8,

    // --- AÑADIDO: Estado del Overlay ---
    // Lo guardamos aquí para que el Amiga500 pueda leerlo fácilmente
    pub overlay: bool,
}

impl Cia {
    pub fn new() -> Self {
        Cia {
            pra: 0,
            prb: 0,
            ddra: 0,
            ddrb: 0,

            // Inicializamos temporizadores
            timer_a: 0xFFFF,
            timer_a_latch: 0xFFFF,
            timer_a_running: false,
            timer_a_irq: false,

            timer_b: 0xFFFF,
            timer_b_latch: 0xFFFF,
            timer_b_running: false,
            timer_b_irq: false,

            icr: 0,

            // El Overlay empieza ACTIVADO (True) al arrancar la máquina
            overlay: true,
        }
    }

    pub fn step(&mut self, cycles: u32) {
        let c = cycles as u16;

        // --- TIMER A ---
        if self.timer_a_running {
            if c >= self.timer_a {
                // Interrupción y recarga
                self.icr |= 0x01;
                self.icr |= 0x80;
                self.timer_a_irq = true;
                self.timer_a = self.timer_a_latch;
            } else {
                self.timer_a -= c;
            }
        }

        // --- TIMER B ---
        if self.timer_b_running {
            if c >= self.timer_b {
                self.icr |= 0x02;
                self.icr |= 0x80;
                self.timer_b_irq = true;
                self.timer_b = self.timer_b_latch;
            } else {
                self.timer_b -= c;
            }
        }
    }

    pub fn read_register(&mut self, reg: u32) -> u8 {
        match reg {
            0x4 => (self.timer_a & 0xFF) as u8,
            0x5 => (self.timer_a >> 8) as u8,
            0x6 => (self.timer_b & 0xFF) as u8,
            0x7 => (self.timer_b >> 8) as u8,
            0xD => {
                // IMPORTANTE: Leer el ICR en la CIA limpia las banderas automáticamente
                let val = self.icr;
                self.icr = 0;

                // --- AÑADIR ESTAS DOS LÍNEAS ---
                // Bajamos las banderas "físicas" para que main.rs deje de pedir interrupciones
                self.timer_a_irq = false;
                self.timer_b_irq = false;
                // -------------------------------
                val
            }
            _ => 0x00,
        }
    }

    // --- EL CORAZÓN DEL TIEMPO ---
    // Esta función resta ciclos a los temporizadores.
    pub fn update(&mut self, cycles: u32) {
        // TIMER A
        if self.timer_a_running {
            if cycles as u16 >= self.timer_a {
                // El tiempo se ha agotado -> Recargamos y marcamos interrupción
                self.timer_a = self.timer_a_latch;
                self.icr |= 0x01; // Bit 0 del ICR = Timer A Underflow
                self.timer_a_irq = true;
            } else {
                self.timer_a -= cycles as u16;
            }
        }

        // TIMER B
        if self.timer_b_running {
            if cycles as u16 >= self.timer_b {
                self.timer_b = self.timer_b_latch;
                self.icr |= 0x02; // Bit 1 del ICR = Timer B Underflow
                self.timer_b_irq = true;
            } else {
                self.timer_b -= cycles as u16;
            }
        }
    }

    // Fichero: src/cia.rs
    // Bloque: Método write_register con soporte para Force Load

    pub fn write_register(&mut self, reg: u32, val: u8) {
        match reg {
            0x0 => self.pra = val,
            0x1 => self.prb = val,
            0x2 => self.ddra = val,
            0x3 => self.ddrb = val,
            // Latch Timer A
            0x4 => self.timer_a_latch =
                (self.timer_a_latch & 0xFF00) | (val as u16),
            0x5 => self.timer_a_latch =
                (self.timer_a_latch & 0x00FF) | ((val as u16) << 8),
            // Latch Timer B
            0x6 => self.timer_b_latch =
                (self.timer_b_latch & 0xFF00) | (val as u16),
            0x7 => self.timer_b_latch =
                (self.timer_b_latch & 0x00FF) | ((val as u16) << 8),
            // Registro de Control A (CRA) - $E
            0xE => {
                self.timer_a_running = (val & 0x01) != 0;
                // Bit 4: Carga inmediata del latch al contador
                if (val & 0x10) != 0 {
                    self.timer_a = self.timer_a_latch;
                }
            }
            // Registro de Control B (CRB) - $F
            0xF => {
                self.timer_b_running = (val & 0x01) != 0;
                if (val & 0x10) != 0 {
                    self.timer_b = self.timer_b_latch;
                }
            }
            _ => {}
        }
    }
}