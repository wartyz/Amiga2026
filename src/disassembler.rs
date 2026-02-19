use crate::amiga500::Amiga500;
use m68k::{AddressBus, dasm::disassemble, CpuType};

pub struct Disassembler;

impl Disassembler {
    /// Lee la instrucción en la dirección PC y devuelve una cadena formateada.
    /// Ejemplo: "$FC0400: MOVE.W D0, (A1)"
    pub fn disassemble(bus: &mut Amiga500, pc: u32) -> String {
        // 1. Leemos el Opcode (la instrucción cruda) de la memoria
        // El 68000 usa instrucciones de 16 bits (Word)
        let opcode = bus.read_word(pc);

        // 2. Desensamblamos pasando el opcode (que es u16, lo que pide la función)
        // La librería nos devuelve el texto y CUÁNTOS BYTES ocupa la instrucción completa.
        let (mut text, size) = disassemble(pc, opcode, CpuType::M68000);

        // 3. MEJORA: Si la instrucción ocupa más de 2 bytes (tiene datos extra),
        // los leemos manualmente y los añadimos al texto para que puedas verlos.
        if size > 2 {
            let mut raw_data = String::new();
            // Iteramos de 2 en 2 bytes hasta completar el tamaño de la instrucción
            let mut offset = 2;
            while offset < size {
                let extra_word = bus.read_word(pc + offset);
                raw_data.push_str(&format!("{:04X} ", extra_word));
                offset += 2;
            }
            // Añadimos los datos crudos al final del texto
            // Ejemplo resultante: "LEA <ea>, A7  [Data: 00F8 0000]"
            text = format!("{:<30} [Data: {}]", text, raw_data.trim());
        }

        format!("${:06X}: {}", pc, text)
    }

    // Versión avanzada: Solo imprime si estamos en la ROM (Kickstart)
    // Útil para no ver millones de líneas de bucles vacíos en RAM.
    /*pub fn print_trace(bus: &mut Amiga500, pc: u32) {
        // La Kickstart suele estar en direcciones altas ($F80000 o $FC0000)
        if pc >= 0xF80000 {
            let line = Self::disassemble(bus, pc);
            println!("[CPU] {}", line);
        }
    }*/
}