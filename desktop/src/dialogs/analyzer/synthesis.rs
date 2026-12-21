//! Bounded exact cover with an equivalent deterministic fallback for larger truth tables.
use super::*;
use std::collections::{HashMap, HashSet};

const WORDS: usize = (1 << MAX_INPUTS) / u64::BITS as usize;
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
struct Rows([u64; WORDS]);

impl Rows {
    fn insert(&mut self, row: usize) {
        self.0[row / 64] |= 1 << (row % 64);
    }

    fn is_empty(self) -> bool {
        self.0.iter().all(|&bits| bits == 0)
    }

    fn without(mut self, other: Self) -> Self {
        for (left, right) in self.0.iter_mut().zip(other.0) {
            *left &= !right;
        }
        self
    }

    fn overlap(self, other: Self) -> u32 {
        self.0
            .iter()
            .zip(other.0)
            .map(|(&a, b)| (a & b).count_ones())
            .sum()
    }

    fn indices(self) -> impl Iterator<Item = usize> {
        self.0.into_iter().enumerate().flat_map(|(word, mut bits)| {
            std::iter::from_fn(move || {
                if bits == 0 {
                    return None;
                }
                let row = word * 64 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                Some(row)
            })
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Cube {
    pub(super) mask: usize,
    pub(super) bits: usize,
    rows: Rows,
}
#[derive(Clone)]
pub(super) struct Plan {
    cubes: Vec<Cube>,
    exact: bool,
}

fn cover(values: &[u8], target: u8) -> Result<Plan, String> {
    let budget = if values.len() <= 64 { 30_000 } else { 2_000 };
    cover_with_budget(values, target, budget)
}

fn cover_with_budget(values: &[u8], target: u8, mut budget: usize) -> Result<Plan, String> {
    if !values.len().is_power_of_two() || values.len() > (1 << MAX_INPUTS) {
        return Err("Tamaño de tabla de verdad inválido".into());
    }
    let mut must = Rows::default();
    for (row, &v) in values.iter().enumerate() {
        if v == target {
            must.insert(row);
        }
    }
    if must.is_empty() {
        return Ok(Plan {
            cubes: vec![],
            exact: true,
        });
    }
    if !values.contains(&(1 - target)) {
        return Ok(Plan {
            cubes: vec![Cube {
                mask: 0,
                bits: 0,
                rows: must,
            }],
            exact: true,
        });
    }

    let dimensions = values.len().ilog2();
    let mut primes = vec![];
    let mut valid = HashSet::new();
    for mask in 0..values.len() {
        let free = (values.len() - 1) ^ mask;
        let mut bits = mask;
        loop {
            let mut rows = Rows::default();
            let mut u = free;
            loop {
                let row = bits | u;
                match values[row] {
                    v if v == target => rows.insert(row),
                    v if v == 1 - target => {
                        rows = Rows::default();
                        break;
                    }
                    _ => (),
                }
                if u == 0 {
                    break;
                }
                u = (u - 1) & free;
            }
            if !rows.is_empty() {
                if !(0..dimensions).any(|b| {
                    let m = mask & !(1 << b);
                    m != mask && valid.contains(&(m, bits & m))
                }) {
                    primes.push(Cube { mask, bits, rows });
                }
                valid.insert((mask, bits));
            }
            if bits == 0 {
                break;
            }
            bits = (bits - 1) & mask;
        }
    }
    // Same deterministic order as the Qt analyzer: fewest terms, fewest
    // literals, then the lexicographic patterns ("-" < "0" < "1").
    let pattern = |p: &Cube| {
        (0..dimensions).rev().fold(0usize, |out, bit| {
            let bit = 1 << bit;
            out * 3
                + if p.mask & bit == 0 {
                    0
                } else if p.bits & bit == 0 {
                    1
                } else {
                    2
                }
        })
    };
    primes.sort_unstable_by_key(|p| (p.mask.count_ones(), pattern(p)));
    let ranks: Vec<_> = primes
        .iter()
        .map(|p| (p.mask.count_ones(), pattern(p)))
        .collect();
    let mut by_row = vec![vec![]; values.len()];
    for (index, prime) in primes.iter().enumerate() {
        for r in prime.rows.indices() {
            by_row[r].push(index);
        }
    }
    let mut selected: Vec<_> = by_row
        .iter()
        .filter_map(|a| if a.len() == 1 { Some(a[0]) } else { None })
        .collect();
    selected.sort_unstable();
    selected.dedup();
    let mut remaining = selected
        .iter()
        .fold(must, |left, &i| left.without(primes[i].rows));

    struct Search<'a> {
        primes: &'a [Cube],
        by_row: &'a [Vec<usize>],
        ranks: &'a [(u32, usize)],
        memo: HashMap<Rows, Vec<usize>>,
        budget: &'a mut usize,
    }
    impl Search<'_> {
        fn run(&mut self, left: Rows, depth: usize) -> Option<Vec<usize>> {
            if left.is_empty() {
                return Some(vec![]);
            }
            if let Some(v) = self.memo.get(&left) {
                return Some(v.clone());
            }
            // Set cover is exponential. Bounds prevent a large edit from
            // monopolizing the UI thread or growing its search stack.
            if depth == 128 || *self.budget == 0 {
                return None;
            }
            *self.budget -= 1;
            let row = left.indices().min_by_key(|&r| self.by_row[r].len())?;
            let mut best: Option<Vec<usize>> = None;
            for &i in &self.by_row[row] {
                let mut candidate = self.run(left.without(self.primes[i].rows), depth + 1)?;
                let at = candidate.partition_point(|&k| k < i);
                candidate.insert(at, i);
                let cost = |v: &[usize]| (v.len(), v.iter().map(|&i| self.ranks[i].0).sum::<u32>());
                if best.as_ref().is_none_or(|b| {
                    cost(&candidate)
                        .cmp(&cost(b))
                        .then_with(|| {
                            candidate
                                .iter()
                                .map(|&j| self.ranks[j].1)
                                .cmp(b.iter().map(|&j| self.ranks[j].1))
                        })
                        .is_lt()
                }) {
                    best = Some(candidate);
                }
            }
            let best = best?;
            self.memo.insert(left, best.clone());
            Some(best)
        }
    }
    let optimal = Search {
        primes: &primes,
        by_row: &by_row,
        ranks: &ranks,
        memo: HashMap::new(),
        budget: &mut budget,
    }
    .run(remaining, 0);
    let exact = optimal.is_some();
    if let Some(best) = optimal {
        selected.extend(best);
    } else {
        // Greedy combined with the same valid implicants never covers a
        // forbidden row; only optimality, not logical equivalence, is lost.
        while !remaining.is_empty() {
            let Some((i, _)) = primes
                .iter()
                .enumerate()
                .rev()
                .map(|(i, cube)| (i, cube.rows.overlap(remaining)))
                .filter(|&(_, n)| n != 0)
                .max_by_key(|&(_, n)| n)
            else {
                return Err("No se pudo cubrir la tabla".into());
            };
            selected.push(i);
            remaining = remaining.without(primes[i].rows);
        }
    }
    selected.sort_unstable();
    Ok(Plan {
        cubes: selected.into_iter().map(|i| primes[i]).collect(),
        exact,
    })
}

impl Table {
    pub(super) fn terms(&self, j: usize, pos: bool) -> Result<&[Cube], String> {
        self.plan(j, pos).map(|p| p.cubes.as_slice())
    }
    pub(super) fn exact(&self, j: usize, pos: bool) -> bool {
        self.plan(j, pos).is_ok_and(|plan| plan.exact)
    }
    fn plan(&self, j: usize, pos: bool) -> Result<&Plan, String> {
        self.covers[j][usize::from(pos)]
            .get_or_init(|| cover(&self.columns[j], u8::from(!pos)))
            .as_ref()
            .map_err(Clone::clone)
    }
    fn operators(&self) -> (&'static str, &'static str) {
        match self.notation {
            2 | 3 => (" ∧ ", " ∨ "),
            4 => (" && ", " | "),
            5 => (" & ", " | "),
            _ => (" · ", " + "),
        }
    }
    pub(super) fn term(&self, p: &Cube, pos: bool) -> String {
        let mut vars = vec![];
        for (i, x) in self.names[0].iter().enumerate() {
            let bit = 1 << (self.names[0].len() - i - 1);
            if p.mask & bit == 0 {
                continue;
            }
            vars.push(if (p.bits & bit == 0) ^ pos {
                match self.notation {
                    0 => x.chars().flat_map(|c| [c, '\u{305}']).collect(),
                    2 => format!("¬{x}"),
                    3 | 5 => format!("~{x}"),
                    4 => format!("!{x}"),
                    _ => format!("{x}'"),
                }
            } else {
                x.clone()
            });
        }
        let (and, or) = self.operators();
        if vars.is_empty() {
            u8::from(!pos).to_string()
        } else if pos {
            format!("({})", vars.join(or))
        } else {
            vars.join(and)
        }
    }
    pub(super) fn equation(&self, j: usize, pos: bool) -> Result<String, String> {
        let terms = self.terms(j, pos)?;
        if terms.is_empty() {
            return Ok(u8::from(pos).to_string());
        }
        let (and, or) = self.operators();
        Ok(terms
            .iter()
            .map(|p| self.term(p, pos))
            .collect::<Vec<_>>()
            .join(if pos { and } else { or }))
    }
    pub(super) fn build(&self, key: &str) -> Result<Value, String> {
        if self.names.iter().any(Vec::is_empty) {
            return Err("Define las entradas y salidas del circuito".into());
        }
        let mut layout = Layout::default();
        for (j, output) in self.names[1].iter().enumerate() {
            if self.filter.is_some_and(|i| i != j) {
                continue;
            }
            let mut terms = vec![];
            for p in self.terms(j, false)? {
                let mut literals = vec![];
                for (i, x) in self.names[0].iter().enumerate() {
                    let bit = 1 << (self.names[0].len() - i - 1);
                    if p.mask & bit != 0 {
                        let leaf = Expr::Input(x.clone());
                        literals.push(if p.bits & bit == 0 {
                            leaf.invert(self.nand)
                        } else {
                            leaf
                        });
                    }
                }
                terms.push(self.combine(literals, true));
            }
            let expr = self.combine(terms, false);
            let end = layout.place(&expr, 0.);
            let mut label = layout.component("NET_LABEL_OUT", (end.0 + 100., end.1));
            label["sheet_label"] = json!(output);
            layout.wires.push(line(end, pins(&label)[0]));
            layout.parts.push(label);
            layout.y += 80.;
        }
        let s = json!({"name":key,"components":layout.parts,"wires":layout.wires});
        extract(&s, false)?;
        Ok(s)
    }
    fn combine(&self, mut args: Vec<Expr>, and: bool) -> Expr {
        if args.is_empty() {
            return Expr::Constant(and);
        }
        if args.len() == 1 {
            return args.pop().unwrap();
        }
        if args.len() > if self.binary { 2 } else { 32 } {
            let rest = args.split_off(args.len() / 2);
            args = vec![self.combine(args, and), self.combine(rest, and)];
        }
        if !self.nand {
            return Expr::Gate(if and { "AND" } else { "OR" }, args);
        }
        if and {
            Expr::Gate("NAND", args).invert(true)
        } else {
            Expr::Gate("NAND", args.into_iter().map(|a| a.invert(true)).collect())
        }
    }
}
enum Expr {
    Input(String),
    Constant(bool),
    Gate(&'static str, Vec<Expr>),
}
impl Expr {
    fn invert(self, nand: bool) -> Self {
        match self {
            Self::Gate("NOT" | "NAND", mut v) if v.len() == 1 => v.pop().unwrap(),
            Self::Constant(b) => Self::Constant(!b),
            arg => Self::Gate(if nand { "NAND" } else { "NOT" }, vec![arg]),
        }
    }
}
#[derive(Default)]
struct Layout {
    parts: Vec<Value>,
    wires: Vec<Value>,
    y: f64,
}
impl Layout {
    fn component(&self, k: &str, p: Pt) -> Value {
        let mut c = catalog::create(&Value::Null, k, p);
        c["name"] = json!(format!("{k}{}", self.parts.len() + 1));
        c
    }
    fn place(&mut self, expr: &Expr, x: f64) -> Pt {
        match expr {
            Expr::Input(_) | Expr::Constant(_) => {
                let c = match expr {
                    Expr::Input(n) => {
                        let mut c = self.component("NET_LABEL_IN", (x, self.y));
                        c["sheet_label"] = json!(n);
                        c
                    }
                    Expr::Constant(b) => {
                        let mut c = self.component("LOGIC_STATE", (x, self.y));
                        c["value"] = json!(u8::from(*b));
                        c
                    }
                    _ => unreachable!(),
                };
                self.y += 100.;
                let p = pins(&c)[0];
                self.parts.push(c);
                p
            }
            Expr::Gate(k, args) => {
                let n = if *k == "NAND" {
                    args.len().max(2)
                } else {
                    args.len()
                };
                let left = x - 160. - n as f64 * 20.;
                let mut sources = args.iter().map(|e| self.place(e, left)).collect::<Vec<_>>();
                let y = ((sources[0].1 + sources.last().unwrap().1) / 40.).round() * 20.;
                let mut c = self.component(k, (x, y));
                c["dig_inputs"] = json!(n);
                let pts = pins(&c);
                if sources.len() < n {
                    let mid = (x - 80., y);
                    self.wires.push(line(sources[0], mid));
                    sources = vec![mid; 2];
                }
                for (i, (start, &end)) in sources.into_iter().zip(&pts[1..]).enumerate() {
                    let lane = x - 80. - 20. * i.min(n - 1 - i) as f64;
                    for (a, b) in [
                        (start, (lane, start.1)),
                        ((lane, start.1), (lane, end.1)),
                        ((lane, end.1), end),
                    ] {
                        if a != b {
                            self.wires.push(line(a, b));
                        }
                    }
                }
                self.parts.push(c);
                pts[0]
            }
        }
    }
}

#[test]
fn generated_truth_tables_are_electrically_equivalent() {
    for binary in [false, true] {
        for nand in [false, true] {
            for values in [
                vec![0, 1, 1, 0, 1, 0, 0, 1],
                vec![0, 1, 2, 1, 0, 0, 1, 0],
                vec![0; 8],
                vec![1; 8],
            ] {
                let table = Table {
                    names: [vec!["A".into(), "B".into(), "C".into()], vec!["Y".into()]],
                    columns: vec![values.clone()],
                    nand,
                    binary,
                    ..Table::default()
                };
                let s = table.build("Gates").unwrap();
                if values == [0, 1, 1, 0, 1, 0, 0, 1] {
                    let index = 2 * usize::from(binary) + usize::from(nand);
                    crate::tests::fixture(
                        &format!("generated-logic-{index}.csin"),
                        json!({"version":"2.1","sheets":[s]}).to_string().as_bytes(),
                    );
                }
                for c in parts(&s)
                    .iter()
                    .filter(|c| logic::digital(kind(c)) && kind(c) != "LOGIC_STATE")
                {
                    if nand {
                        assert_eq!(kind(c), "NAND");
                    }
                    if binary {
                        assert!(pins(c).len() <= 3);
                    }
                }
                for (i, &expected) in values.iter().enumerate().filter(|&(_, v)| *v != 2) {
                    let mut test = s.clone();
                    for (j, n) in ["A", "B", "C"].iter().enumerate() {
                        test["components"].as_array_mut().unwrap().push(json!({"type":"LOGIC_STATE","name":n,"node1":n,"x":600+j*200,"value":(i>>(2-j))&1}));
                    }
                    let result = sim::run(&test, Analysis::Dc).unwrap();
                    assert_eq!(
                        result.rows[0][parts(&s).len() - 1].volts[0],
                        expected as f64,
                        "{binary} {nand} {values:?} {i}"
                    );
                }
            }
        }
    }
}

#[test]
fn both_covers_reproduce_all_three_variable_functions() {
    for function in 0..=255u8 {
        let values: Vec<_> = (0..8).map(|i| (function >> i) & 1).collect();
        for target in [0, 1] {
            let terms = cover(&values, target).unwrap().cubes;
            for (row, &value) in values.iter().enumerate() {
                let covered = terms.iter().any(|term| row & term.mask == term.bits);
                assert_eq!(covered, value == target, "{function} {target} {row}");
            }
        }
    }
}

#[test]
fn tied_minimum_cover_uses_same_patterns_and_order_as_qt() {
    let values = [1, 1, 1, 0, 0, 0, 1, 1];
    let cubes: Vec<_> = cover(&values, 1)
        .unwrap()
        .cubes
        .into_iter()
        .map(|p| (p.mask, p.bits))
        .collect();
    // Qt: -10, 00-, 11- (the latter two are essential).
    assert_eq!(cubes, [(0b011, 0b010), (0b110, 0), (0b110, 0b110)]);
    let table = Table {
        names: [vec!["A".into(), "B".into(), "C".into()], vec!["Y".into()]],
        columns: vec![values.into()],
        ..Table::default()
    };
    assert_eq!(
        table.equation(0, false).unwrap(),
        "B · C' + A' · B' + A · B"
    );
    let equations: Vec<_> = (0..=255u8)
        .map(|function| {
            let mut table = Table {
                covers: Default::default(),
                ..table.clone()
            };
            table.columns[0] = (0..8).map(|i| (function >> i) & 1).collect();
            [
                table.equation(0, false).unwrap(),
                table.equation(0, true).unwrap(),
            ]
        })
        .collect();
    crate::tests::fixture(
        "truth-cover-3.json",
        json!(equations).to_string().as_bytes(),
    );
}

#[test]
fn higher_input_equations_cross_word_boundaries_and_match_qt_fixtures() {
    let mut fixtures = vec![];
    for n in [7usize, 8, 10] {
        let table = Table {
            names: [
                (0..n)
                    .map(|j| ((b'A' + j as u8) as char).to_string())
                    .collect(),
                vec!["Y".into()],
            ],
            columns: vec![
                (0..(1 << n))
                    .map(|i| {
                        let a = i & (1 << (n - 1)) != 0;
                        let b = i & (1 << (n - 2)) != 0;
                        u8::from(a ^ b)
                    })
                    .collect(),
            ],
            ..Table::default()
        };
        for pos in [false, true] {
            assert!(table.exact(0, pos));
            let terms = table.terms(0, pos).unwrap();
            for (row, &value) in table.columns[0].iter().enumerate() {
                let covers = terms.iter().any(|term| row & term.mask == term.bits);
                assert_eq!(covers, value == u8::from(!pos));
            }
        }
        assert_eq!(table.equation(0, false).unwrap(), "A' · B + A · B'");
        assert_eq!(table.equation(0, true).unwrap(), "(A + B) · (A' + B')");
        if n < 10 {
            fixtures.push(json!({
                "inputs": table.names[0],
                "values": table.columns[0],
                "sop": table.equation(0, false).unwrap(),
                "pos": table.equation(0, true).unwrap(),
            }));
        }
        let schematic = table.build("Extended XOR").unwrap();
        for row in [0, 1 << (n - 2), 1 << (n - 1), (1 << n) - 1] {
            let mut circuit = schematic.clone();
            for (j, input) in table.names[0][..2].iter().enumerate() {
                circuit["components"].as_array_mut().unwrap().push(json!({
                    "type":"LOGIC_STATE","name":input,"node1":input,
                    "x":600+j*200,"value":(row>>(n-1-j))&1
                }));
            }
            let result = sim::run(&circuit, Analysis::Dc).unwrap();
            assert_eq!(
                result.rows[0][parts(&schematic).len() - 1].volts[0],
                f64::from(table.columns[0][row])
            );
        }
    }
    crate::tests::fixture(
        "truth-cover-expanded.json",
        json!(fixtures).to_string().as_bytes(),
    );
}

#[test]
fn exhausted_cover_budget_never_changes_any_defined_row() {
    let base = [1, 1, 1, 0, 0, 0, 1, 1];
    let values: Vec<_> = (0..1024).map(|i| base[i >> 7]).collect();
    let plan = cover_with_budget(&values, 1, 0).unwrap();
    assert!(!plan.exact);
    assert_eq!(plan.cubes.len(), 3);
    for (i, &v) in values.iter().enumerate() {
        assert_eq!(
            plan.cubes.iter().any(|cube| i & cube.mask == cube.bits),
            v == 1,
            "row {i}"
        );
    }
}
