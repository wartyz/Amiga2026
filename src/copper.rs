/*// El Copper es un coprocesador muy sencillo pero potente: es básicamente un autómata
// que lee su propia lista de instrucciones de la RAM y las ejecuta para liberar de
// trabajo a la CPU. Solo tiene tres instrucciones: MOVE (escribir en un registro),
// WAIT (esperar a una posición de pantalla) y SKIP (saltar si se cumple una condición).

// Una instrucción del Copper siempre tiene 32 bits (4 bytes):
//   - Palabra 1: Dirección del registro o posición de espera.
//   - Palabra 2: Dato a escribir o máscara de espera.

pub struct Copper {
    pub pc: u32,          // Puntero de instrucciones del Copper
    pub enabled: bool,    // ¿Está el DMA del Copper activo?
    pub waiting: bool,    // ¿Está el Copper esperando a una posición de pantalla?
    pub wait_v: u32,      // Posición vertical que espera
    pub wait_h: u32,      // Posición horizontal que espera
    pub wait_v_mask: u32, // Nueva máscara vertical
    pub wait_h_mask: u32, // Nueva máscara horizontal
    pub ir1: u16,         // Primera palabra de la instrucción
    pub ir2: u16,         // Segunda palabra de la instrucción
}

impl Copper {
    pub fn new() -> Self {
        Copper {
            pc: 0,
            enabled: false,
            waiting: false,
            wait_v: 0,
            wait_h: 0,
            wait_v_mask: 0x7F, // Por defecto comparamos todo
            wait_h_mask: 0x7F,
            ir1: 0,
            ir2: 0,
        }
    }

    // El Copper da un paso cada vez que Agnus le da permiso (ciclos libres)
    /*pub fn execute_step(&mut self, bus: &mut dyn m68k::AddressBus, v_cnt: u32, h_cnt: u32) {
        if !self.enabled { return; }

        if self.waiting {
            // Lógica de espera: El bit 0 de IR1 indica si es un WAIT o un MOVE
            // Si v_cnt y h_cnt han alcanzado el objetivo, dejamos de esperar
            if v_cnt >= self.wait_v && h_cnt >= self.wait_h {
                self.waiting = false; 
                self.pc += 4;
            }
            return;
        }

        // 1. Leer instrucción de la RAM (4 bytes)
        self.ir1 = bus.read_word(self.pc);
        self.ir2 = bus.read_word(self.pc + 2);

        // 2. Decodificar
        if (self.ir1 & 0x0001) == 0 {
            // --- INSTRUCCIÓN MOVE ---
            // Escribe el dato IR2 en el registro $DFF000 + offset IR1
            let target_reg = 0xDFF000 | (self.ir1 & 0x1FE) as u32;
            bus.write_word(target_reg, self.ir2);
            self.pc += 4;
        } else {
            // --- INSTRUCCIÓN WAIT ---
            self.wait_v = (self.ir1 >> 8) as u32;
            self.wait_h = (self.ir1 & 0xFE) as u32;
            self.waiting = true;

            // Si es el final de la lista ($FFFF $FFFE)
            if self.ir1 == 0xFFFF && self.ir2 == 0xFFFE {
                self.enabled = false;
                println!(" -> [COPPER] Lista finalizada.");
            }
        }
    }*/

    // El Copper da un paso cada vez que Agnus le da permiso (ciclos libres)
    /*pub fn step(&mut self, v_cnt: u32, h_cnt: u32) -> bool {
        if !self.enabled { return false; }

        // Si estamos esperando a una posición de pantalla...
        if self.waiting {
            if v_cnt >= self.wait_v && h_cnt >= self.wait_h {
                self.waiting = false;
                // Al terminar el WAIT, el PC avanza a la siguiente instrucción
                self.pc += 4;
            }
            return false;
        }

        true // Devuelve true si está listo para leer una instrucción
    }*/
}*/


#[derive(Clone, Debug, Default)]
pub struct Copper {
    pub pc: u32,          // Puntero de instrucciones
    pub enabled: bool,    // DMA activo
    pub waiting: bool,    // En estado de espera

    // Estado interno para WAIT
    pub wait_v: u32,
    pub wait_h: u32,
    pub wait_v_mask: u32,
    pub wait_h_mask: u32,

    // --- CAMPO FALTANTE AÑADIDO ---
    pub wait_bfd: bool,   // Blitter Finished Disable (1=No esperar, 0=Esperar)

    // Debug helpers
    pub ir1: u16,
    pub ir2: u16,
}

impl Copper {
    pub fn new() -> Self {
        Self {
            pc: 0,
            enabled: false,
            waiting: false,
            wait_v: 0,
            wait_h: 0,
            wait_v_mask: 0x7F,
            wait_h_mask: 0x7F,
            wait_bfd: true, // Por defecto no esperamos al Blitter
            ir1: 0,
            ir2: 0,
        }
    }
}