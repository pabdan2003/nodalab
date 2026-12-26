// SPDX-License-Identifier: MIT
//! Boards share a column address space, but never share power via that address.
use super::*;
const MAX_BOARDS: usize = 32;

pub(super) fn location(sizes: &[usize], h: Hole) -> (usize, usize) {
    let mut col = h / ROWS;
    for (i, &width) in sizes.iter().enumerate() {
        if col < width {
            return (i, col);
        }
        col -= width;
    }
    (sizes.len(), col)
}

impl Assembly {
    pub(super) fn label(&self, h: Hole) -> String {
        let (i, col) = location(&self.sizes, h);
        if self.sizes.len() == 1 {
            label(h)
        } else {
            format!("{}·{}", i + 1, label(col * ROWS + h % ROWS))
        }
    }
    pub(super) fn strip(&self, h: Hole) -> usize {
        let r = h % ROWS;
        if (2..12).contains(&r) || h / ROWS < self.sizes[0] {
            return strip(h);
        }
        let (i, _) = location(&self.sizes, h);
        3 + 2 * self.cols + 4 * (i - 1) + if r < 2 { r } else { r - 10 }
    }
    pub(super) fn resize(&mut self, i: usize, size: usize) -> Result<(), String> {
        if !matches!(size, 0 | 30 | 63) || i > self.sizes.len() {
            return Err("Tamaño inválido".into());
        }
        if i == self.sizes.len() {
            if size == 0 || i >= MAX_BOARDS {
                return Err("Máximo 32 protoboards".into());
            }
            self.sizes.push(size);
        } else {
            let offset = self.sizes[..i].iter().sum::<usize>();
            let old = self.sizes[i];
            let cut = (offset + size) * ROWS..(offset + old) * ROWS;
            if size == 0 && self.sizes.len() == 1 {
                return Err("Conserva al menos un protoboard".into());
            }
            if self
                .pins
                .iter()
                .flatten()
                .chain(self.leads.iter().flatten())
                .any(|h| cut.contains(h))
            {
                return Err("Mueve las piezas y los puentes de esa zona primero · Move parts and jumpers first".into());
            }
            if size == 0
                && i == 0
                && self
                    .leads
                    .iter()
                    .flatten()
                    .any(|h| h / ROWS < old + self.sizes[1] && !(2..12).contains(&(*h % ROWS)))
            {
                return Err("Desconecta los rieles del segundo banco antes de cambiar la tierra · Disconnect board 2 rails first".into());
            }
            for h in self
                .pins
                .iter_mut()
                .flatten()
                .chain(self.leads.iter_mut().flatten())
            {
                if *h >= cut.end {
                    *h = *h - old * ROWS + size * ROWS;
                }
            }
            if size == 0 {
                self.sizes.remove(i);
            } else {
                self.sizes[i] = size;
            }
        }
        self.cols = self.sizes.iter().sum();
        Ok(())
    }

    pub(super) fn layout(
        &mut self,
        s: &Value,
        nets: &[Vec<isize>],
        restore: bool,
        legacy: bool,
    ) -> Result<(), String> {
        let saved = &s["breadboard"];
        self.module = saved["module"].as_bool().unwrap_or(true);
        if !self.module {
            self.rails = [0; 2];
        }
        if !saved["sizes"].is_null() {
            self.sizes =
                serde_json::from_value(saved["sizes"].clone()).map_err(|_| "Bancos inválidos")?;
            if self.sizes.is_empty()
                || self.sizes.len() > MAX_BOARDS
                || self.sizes.iter().any(|w| !matches!(w, 30 | 63))
            {
                return Err("Bancos inválidos".into());
            }
        } else if saved["layout"][3] == 63 {
            self.sizes.push(63);
        }
        let automatic = self.sizes.is_empty();
        if automatic {
            self.sizes.push(30);
        }
        self.cols = self.sizes.iter().sum();
        self.signature = signature(s, nets, self.sources, self.cols);
        let restoring = restore
            && [0, 2, 3]
                .into_iter()
                .all(|i: usize| saved["layout"][i] == self.signature[i]);
        let mut x = [0; 2];
        let mut bank = 0;
        let mut base = 0;
        for (i, c) in parts(s).iter().enumerate() {
            let n = nets[i].len();
            if self.sources.contains(&Some(i)) || kind(c) == "GND" || n == 0 {
                self.pins.push(vec![]);
                continue;
            }
            if restoring {
                self.pins.push(vec![0; n]);
                continue;
            }
            let k = if legacy { "" } else { kind(c) };
            let dual = tht::dual(k, n);
            let span = sockets(7, n, k).iter().max().unwrap() / ROWS + 1;
            if span > 63 {
                return Err(format!("{} · Más de 63 columnas", name(c)));
            }
            loop {
                let side = usize::from(x[1] < x[0]);
                let col = if dual { x[0].max(x[1]) } else { x[side] };
                if col + span <= self.sizes[bank] {
                    let row = if dual { 7 } else { [4, 9][side] };
                    self.pins.push(sockets((base + col) * ROWS + row, n, k));
                    x[side] = col + span + 2;
                    if dual {
                        x = [x[side]; 2]
                    }
                    break;
                }
                if automatic && bank == 0 && self.sizes[0] == 30 {
                    self.sizes[0] = 63;
                    continue;
                }
                base += self.sizes[bank];
                bank += 1;
                x = [0; 2];
                if bank == MAX_BOARDS {
                    return Err("Máximo 32 protoboards".into());
                }
                if bank == self.sizes.len() {
                    self.sizes.push(63);
                }
            }
        }
        if !restoring && bank == 0 {
            let margin = (self.sizes[0] + 2 - x[0].max(x[1])) / 2;
            for h in self.pins.iter_mut().flatten() {
                *h += margin * ROWS;
            }
        }
        self.cols = self.sizes.iter().sum();
        self.signature[3] = json!(self.cols);
        Ok(())
    }
}
