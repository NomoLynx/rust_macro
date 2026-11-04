use rust_macro::GetMut;

#[derive(GetMut)]
struct Borrowed<'a> {
    name: &'a str,
}

#[derive(GetMut)]
struct Plain {
    count: i32,
}

fn main() {
    let src = String::from("hello");
    let mut b = Borrowed { name: &src };
    *b.get_name_mut() = "world";

    let mut p = Plain { count: 1 };
    *p.get_count_mut() = 2;
}
