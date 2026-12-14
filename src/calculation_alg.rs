#[derive(Debug)]
pub struct Relations {
    pub src: usize,
    pub dst: usize,
    pub freq: u32,
}

type Amount = i32;

#[derive(Debug)]
pub struct People {
    pub name: Vec<String>,
    pub state: Vec<Amount>,
}

impl People {
    pub fn new() -> Self {
        Self {
            name: Vec::new(),
            state: Vec::new(),
        }
    }

    pub fn add_person(&mut self, name: impl Into<String>) -> usize {
        let id = self.name.len();
        self.name.push(name.into());
        self.state.push(0);
        id
    }
}

#[derive(Debug)]
pub struct CalState {
    pub people: People,
    pub rel: Vec<Relations>,
}

impl CalState {
    pub fn new() -> Self {
        Self {
            people: People::new(),
            rel: Vec::new(),
        }
    }

    pub fn add_person(&mut self, name: impl Into<String>) -> usize {
        self.people.add_person(name)
    }

    pub fn add_transaction(&mut self, src: usize, dst: usize, amount: Amount) {
        if src >= self.people.name.len() || dst >= self.people.name.len() {
            return;
        }

        let first_way = self.rel.iter().position(|x| x.src == src && x.dst == dst);
        match first_way {
            Some(p) => {
                self.rel[p].freq += 1;
            }
            None => {
                self.rel.push(Relations { src, dst, freq: 1 });
            }
        };
        self.people.state[src] += amount;
        self.people.state[dst] -= amount;
    }
}

fn calc_expense(state: &mut CalState) -> Vec<Transactions> {
    let mut trans: Vec<Transactions> = Vec::with_capacity(state.people.name.len());
    state.rel.sort_by(|a, b| a.freq.cmp(&b.freq).reverse());

    for relation in &state.rel {
        let src_id = relation.src;
        let dst_id = relation.dst;
        let src_amount = state.people.state[src_id];
        let dst_amount = state.people.state[dst_id];
        if src_amount <= 0 || dst_amount >= 0 {
            continue;
        }

        let trans_amount = src_amount.min(dst_amount.abs());
        trans.push(Transactions {
            src: src_id,
            dst: dst_id,
            amount: trans_amount as u32,
            src_name: state.people.name[src_id].clone(),
            dst_name: state.people.name[dst_id].clone(),
        });

        state.people.state[src_id] -= trans_amount;
        state.people.state[dst_id] += trans_amount;
    }

    while state.people.state.iter().any(|&x| x != 0) {
        // Find max
        let (max_id, max_amount) = state
            .people
            .state
            .iter()
            .copied()
            .enumerate()
            .max_by_key(|(_, amount)| *amount)
            .unwrap();
        // Find min
        let (min_id, min_amount) = state
            .people
            .state
            .iter()
            .copied()
            .enumerate()
            .min_by_key(|(_, amount)| *amount)
            .unwrap();

        let transfer = max_amount.min(min_amount.abs());

        match trans
            .iter()
            .position(|x| x.src == max_id && x.dst == min_id)
        {
            Some(p) => {
                trans[p].amount += transfer as u32;
            }
            None => {
                trans.push(Transactions {
                    src: max_id,
                    dst: min_id,
                    amount: transfer as u32,
                    src_name: state.people.name[max_id].clone(),
                    dst_name: state.people.name[min_id].clone(),
                });
            }
        }
        state.people.state[max_id] -= transfer;
        state.people.state[min_id] += transfer;
    }

    trans
}

#[derive(Debug)]
struct Transactions {
    src: usize,
    src_name: String,
    dst: usize,
    dst_name: String,
    amount: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_trans() {
        let mut calc = CalState::new();
        let rasmus = calc.add_person("Rasmus");
        let anso = calc.add_person("Anne Sofie");
        let niels = calc.add_person("Niels");
        let amalie = calc.add_person("Amalie");

        calc.add_transaction(rasmus, anso, 5000);
        calc.add_transaction(rasmus, niels, 5000);
        calc.add_transaction(rasmus, amalie, 5000);
        calc.add_transaction(niels, rasmus, 6000);
        calc.add_transaction(amalie, anso, 2000);
        calc.add_transaction(niels, rasmus, 10000);
        calc.add_transaction(amalie, anso, 5000);

        dbg!(&calc);
        let transactions = calc_expense(&mut calc);

        dbg!(calc);

        dbg!(transactions);
        assert!(false);
    }
}
