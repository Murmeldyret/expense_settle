use cached::{cached, ClearCache};

#[cached]
fn test_func(x: i32) -> i32 { x }

fn main() {
    test_func(1);
    ClearCache::clear(&test_func);
    println!("Success!");
}
