use rust_macro::EnumAccessors;

#[derive(EnumAccessors)]
enum Borrowed<'a> {
    Item(&'a str),
}

#[derive(EnumAccessors)]
enum Plain {
    Pair(i32, bool),
}

fn main() {
    let src = String::from("hello");
    let mut borrowed = Borrowed::Item(&src);
    let _ = borrowed.get_item();
    let _ = borrowed.get_item_mut();

    let mut plain = Plain::Pair(1, true);
    let _ = plain.get_pair();
    if let Some((x, y)) = plain.get_pair_mut() {
        *x = 2;
        *y = false;
    }
}
