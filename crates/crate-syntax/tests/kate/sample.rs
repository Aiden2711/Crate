//! Crate docs
use std::collections::HashMap;
/// Doc comment
#[derive(Debug, Clone)]
pub struct Foo<'a, T: Clone> {
    name: &'a str,
    map: HashMap<String, Vec<T>>,
}
impl<'a, T: Clone> Foo<'a, T> {
    const MAX: usize = 10;
    pub fn new(name: &'a str) -> Self {
        let mut x = 0x1F + 1_000 + 1.5 as usize;
        println!("hi {}\n", name);
        match x { 0 => return Self::default(), Some(n) if n > 1 => {}, _ => panic!("no") }
        for i in 0..10 { x += i; if !true && false { break } else { continue } }
        let c = 'a'; let s = r"raw"; /* block */
        self.map.get(name).unwrap_or_else(|| None)
    }
}
