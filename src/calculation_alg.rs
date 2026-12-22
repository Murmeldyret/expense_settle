use uuid::Uuid;

#[derive(Debug)]
pub struct Relations {
    pub src: usize,
    pub dst: usize,
    pub freq: u32,
}

type Amount = i32;

#[derive(Debug)]
pub struct People {
    pub id: Vec<Uuid>,
    state: Vec<Amount>,
}

impl People {
    pub fn new() -> Self {
        Self {
            id: Vec::new(),
            state: Vec::new(),
        }
    }

    pub fn add_person(&mut self, id: Uuid) -> usize {
        let index = self.id.len();
        self.id.push(id);
        self.state.push(0);
        index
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

    pub fn add_person(&mut self, id: Uuid) -> usize {
        self.people.add_person(id)
    }

    pub fn add_expense(&mut self, src: usize, dst: usize, amount: Amount) {
        if src >= self.people.id.len() || dst >= self.people.id.len() {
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

    pub fn add_transaction(&mut self, src: usize, dst: usize, amount: Amount) {
        if src >= self.people.id.len() || dst >= self.people.id.len() {
            return;
        }

        self.people.state[src] += amount;
        self.people.state[dst] -= amount;
    }
}

pub fn calc_expense(state: &mut CalState) -> Vec<Transactions> {
    let mut trans: Vec<Transactions> = Vec::with_capacity(state.people.id.len());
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
            src: dst_id,
            dst: src_id,
            amount: trans_amount as u32,
            src_uuid: state.people.id[dst_id],
            dst_uuid: state.people.id[src_id],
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
            .position(|x| x.dst == max_id && x.src == min_id)
        {
            Some(p) => {
                trans[p].amount += transfer as u32;
            }
            None => {
                trans.push(Transactions {
                    src: min_id,
                    dst: max_id,
                    amount: transfer as u32,
                    src_uuid: state.people.id[min_id],
                    dst_uuid: state.people.id[max_id],
                });
            }
        }
        state.people.state[max_id] -= transfer;
        state.people.state[min_id] += transfer;
    }

    trans
}

#[derive(Debug)]
pub struct Transactions {
    pub src: usize,
    pub src_uuid: Uuid,
    pub dst: usize,
    pub dst_uuid: Uuid,
    pub amount: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cal() {
        let mut state = CalState::new();
        let a = state.add_person(Uuid::new_v4());
        let b = state.add_person(Uuid::new_v4());

        state.add_expense(a, b, 100);
        state.add_transaction(b, a, 100);

        let opt = calc_expense(&mut state);
        assert_eq!(opt.len(), 0);
    }
}
