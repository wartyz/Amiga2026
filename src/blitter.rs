// Fichero: src/blitter.rs

pub struct Blitter {
    pub bltcon0: u16,
    pub bltcon1: u16,
    pub bltafwm: u16,
    pub bltalwm: u16,
    pub bltapt: u32,
    pub bltbpt: u32,
    pub bltcpt: u32,
    pub bltdpt: u32,
    pub bltsize: u16,
    pub busy: bool,
}

impl Blitter {
    pub fn new() -> Self {
        Blitter {
            bltcon0: 0,
            bltcon1: 0,
            bltafwm: 0,
            bltalwm: 0,
            bltapt: 0,
            bltbpt: 0,
            bltcpt: 0,
            bltdpt: 0,
            bltsize: 0,
            busy: false,
        }
    }

    pub fn write_register(&mut self,
                          reg: u16,
                          val: u16,
                          ram: &mut Vec<u8>,
                          rom: &Vec<u8>) {
        match reg {
            0x040 => self.bltcon0 = val,
            // AÑADIDO: Soporte para BLTCON1
            0x042 => self.bltcon1 = val,
            0x050 => self.bltapt = (self.bltapt & 0xFFFF) |
                ((val as u32) << 16),
            0x052 => self.bltapt = (self.bltapt & 0xFFFF0000) |
                (val as u32),
            0x054 => self.bltdpt = (self.bltdpt & 0xFFFF) |
                ((val as u32) << 16),
            0x056 => self.bltdpt = (self.bltdpt & 0xFFFF0000) |
                (val as u32),
            0x058 => {
                self.bltsize = val;
                self.busy = true;
                self.blit_copy(ram, rom);
                self.busy = false;
            }
            _ => {}
        }
    }

    fn blit_copy(&mut self, ram: &mut Vec<u8>, rom: &Vec<u8>) {
        let h = (self.bltsize >> 6) as usize;
        let w = (self.bltsize & 0x3F) as usize;
        if h == 0 || w == 0 { return; }

        let mut addr_a = self.bltapt;
        let mut addr_d = self.bltdpt;

        let fill_mode = (self.bltcon1 & 0x000C) != 0;
        let inclusive = (self.bltcon1 & 0x0008) != 0;

        // Determinar si el Canal A está habilitado (Bit 11 de BLTCON0)
        // Si no hay canales activos, suele usarse para rellenos con FCI
        let use_a = (self.bltcon0 & 0x0800) != 0;

        for _y in 0..h {
            let mut fill_carry = (self.bltcon1 & 0x0004) >> 2;

            for _x in 0..w {
                // Si el Canal A no está activo, leemos 0 o usamos un valor predeterminado
                let mut data = if use_a || self.bltcon0 == 0 {
                    self.read_word_bus(ram, rom, addr_a)
                } else {
                    0
                };

                // Lógica de Minterm simplificada: 
                // Si es 0x0F00 (Copia A a D) o si BLTCON0 es 0 (test simple)
                // mantenemos 'data'. Si no, aplicamos lógica (pendiente de implementar completa)

                if fill_mode {
                    let mut result = 0u16;
                    for i in 0..16 {
                        let bit = (data >> i) & 1;
                        if inclusive {
                            let out = bit | fill_carry;
                            fill_carry ^= bit;
                            if out != 0 { result |= 1 << i; }
                        } else {
                            fill_carry ^= bit;
                            if fill_carry != 0 { result |= 1 << i; }
                        }
                    }
                    data = result;
                }

                self.write_word_ram(ram, addr_d, data);

                // Solo incrementamos si el canal está activo (en un test simple, siempre incrementamos)
                addr_a = addr_a.wrapping_add(2);
                addr_d = addr_d.wrapping_add(2);
            }
        }
    }

    fn read_word_bus(&self,
                     ram: &Vec<u8>,
                     rom: &Vec<u8>,
                     addr: u32) -> u16 {
        let addr = addr & 0xFFFFFF;
        if addr >= 0xF80000 {
            let len = rom.len();
            let offset = (addr - 0xF80000) as usize % len;
            u16::from_be_bytes([rom[offset], rom[(offset + 1) % len]])
        } else {
            let len = ram.len();
            let offset = addr as usize % len;
            u16::from_be_bytes([ram[offset], ram[(offset + 1) % len]])
        }
    }

    fn write_word_ram(&self, ram: &mut Vec<u8>, addr: u32, val: u16) {
        let len = ram.len();
        let offset = (addr as usize) % len;
        let bytes = val.to_be_bytes();
        ram[offset] = bytes[0];
        ram[(offset + 1) % len] = bytes[1];
    }
}