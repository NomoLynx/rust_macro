use rust_macro::Accessors;

#[derive(Accessors)]
struct Borrowed<'a> {
    name: &'a str,
}

#[derive(Accessors)]
struct Plain {
    count: i32,
}

fn main() {
    let src = String::from("hello");
    let mut b = Borrowed { name: &src };
    b.get_name();
    b.set_name("world");

    let mut p = Plain { count: 1 };
    p.get_count();
    p.set_count(2);
}
