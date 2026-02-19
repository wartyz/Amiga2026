// Este chip lee los bits de la RAM basándose en unos punteros

pub struct Denise {
    pub bpl_ptr: [u32; 6],
    pub bpl_con0: u16,
    pub bpl_con1: u16,
    pub bpl_mod: [i16; 2],
    pub ddf_strt: u8,
    pub ddf_stop: u8,
    pub diw_strt: u16,
    pub diw_stop: u16,
    pub spr_dat: [[u16; 2]; 8],
    pub clxdat: u16, // <--- AÑADIDO: Registro de Colisiones
}

impl Denise {
    pub fn new() -> Self {
        Denise {
            bpl_ptr: [0; 6],
            bpl_con0: 0,
            bpl_con1: 0,
            bpl_mod: [0; 2],
            ddf_strt: 0x38,
            ddf_stop: 0xD0,
            diw_strt: 0x2C81,
            diw_stop: 0xF4C1,
            spr_dat: [[0; 2]; 8],
            clxdat: 0,
        }
    }

    pub fn is_fetching(&self, h_cnt: u32) -> bool {
        let h_pos = (h_cnt / 2) as u8;
        h_pos >= self.ddf_strt && h_pos < self.ddf_stop
    }
    // En src/denise.rs

    // En src/denise.rs

    pub fn is_visible(&self, h_cnt: u32, v_cnt: u32) -> bool {
        // 1. Decodificar DIWSTRT (Inicio de ventana)
        let v_start = (self.diw_strt >> 8) as u32;
        let h_start = (self.diw_strt & 0xFF) as u32;

        // 2. Decodificar DIWSTOP (Fin de ventana)
        let mut v_stop = (self.diw_stop >> 8) as u32;
        if v_stop < v_start { v_stop += 256; } // Wrap-around vertical

        // H_STOP es más complejo (bits altos en otro registro), 
        // pero para el arranque nos basta saber el inicio.

        // 3. Comprobación Vertical
        let in_v = v_cnt >= v_start && v_cnt < v_stop;

        // 4. Comprobación Horizontal (LA CORRECCIÓN) 🛠️
        // Los registros (h_start) están en Alta Resolución (0-454).
        // Tu h_cnt está en ciclos CPU (0-227).
        // Multiplicamos h_cnt * 2 para comparar peras con peras.

        let h_hires = h_cnt * 2;

        // El Amiga tiene un retardo interno, pero normalmente si pasamos h_start
        // ya deberíamos estar pintando.
        let in_h = h_hires >= h_start;

        in_v && in_h
    }
    /// Obtiene el color de un píxel específico consultando los bitplanes en RAM
    pub fn get_pixel_color(&self, ram: &[u8], h_cnt: u32, v_cnt: u32) -> u8 {
        let delay = (self.bpl_con1 & 0x000F) as u32;
        if h_cnt < delay { return 0; }
        let adj_h = h_cnt - delay;

        let is_hires = (self.bpl_con0 & 0x8000) != 0;
        let num_planes = ((self.bpl_con0 >> 12) & 7) as usize;
        if num_planes == 0 { return 0; }

        let bytes_per_line = if is_hires { 80 } else { 40 };
        let byte_offset = (adj_h / 8) as usize;
        let bit_index = 7 - (adj_h % 8);

        let mut color_idx = 0u8;
        for i in 0..num_planes {
            let base_addr = self.bpl_ptr[i] as usize;
            let modulo = self.bpl_mod[i % 2] as usize;
            let line_offset = v_cnt as usize * (bytes_per_line + modulo);
            let final_addr = base_addr + line_offset + byte_offset;

            if final_addr < ram.len() {
                let bit = (ram[final_addr] >> bit_index) & 1;
                color_idx |= bit << i;
            }
        }
        color_idx
    }
    
    pub fn get_combined_color(&mut self, ram: &[u8], h_cnt: u32, v_cnt: u32) -> u8 {
        // 1. Obtenemos el color del fondo
        let bg_color = self.get_pixel_color(ram, h_cnt, v_cnt);

        // 2. Lógica de Sprite 0
        let bit_idx = 15 - (h_cnt % 16);
        let spr_bit_a = (self.spr_dat[0][0] >> bit_idx) & 1;
        let spr_bit_b = (self.spr_dat[0][1] >> bit_idx) & 1;
        let spr_color = (spr_bit_b << 1) | spr_bit_a;

        // 3. REGISTRO DE COLISIÓN (CLXDAT)
        // Según el manual de hardware del Amiga, el bit 0 se activa 
        // si hay solapamiento entre Sprite 0 y cualquier Bitplane.
        if bg_color != 0 && spr_color != 0 {
            self.clxdat |= 0x0001;
        }

        // 4. Prioridad de salida (Sprites sobre Bitplanes)
        if spr_color != 0 {
            return 16 + spr_color as u8;
        }
        bg_color
    }

    // Nota: Recuerda que CLXDAT se limpia al leerlo desde el Bus
    pub fn read_clxdat(&mut self) -> u16 {
        let val = self.clxdat;
        self.clxdat = 0; // Clear on read
        val
    }
}