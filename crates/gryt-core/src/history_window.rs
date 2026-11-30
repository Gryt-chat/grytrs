pub const CAP: usize = 300;
pub const PRESENT_KEPT: usize = 50;

pub fn keep_oldest<T>(list: &mut Vec<T>) {
    list.truncate(CAP);
}

pub fn keep_newest<T>(list: &mut Vec<T>) -> bool {
    let over = list.len().saturating_sub(CAP);
    list.drain(..over);
    over > 0
}

pub fn detach<T: Clone>(list: &mut Vec<T>) -> Option<Vec<T>> {
    if list.len() <= CAP {
        return None;
    }
    let present = list[list.len() - PRESENT_KEPT..].to_vec();
    list.truncate(CAP);
    Some(present)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_keep_the_end_nearest_the_reader() {
        let mut a: Vec<u32> = (0..350).collect();
        keep_oldest(&mut a);
        assert_eq!((a.len(), a[0], a[299]), (300, 0, 299));
        let mut b: Vec<u32> = (0..350).collect();
        assert!(keep_newest(&mut b));
        assert_eq!((b.len(), b[0], b[299]), (300, 50, 349));
        let mut c: Vec<u32> = (0..300).collect();
        assert!(!keep_newest(&mut c) && c.len() == 300);
    }

    #[test]
    fn detach_splits_a_long_list_into_window_and_present() {
        let mut list: Vec<u32> = (0..350).collect();
        let present = detach(&mut list).expect("over the cap");
        assert_eq!((list.len(), list[299]), (300, 299));
        assert_eq!((present.len(), present[0], present[49]), (50, 300, 349));
        let mut short: Vec<u32> = (0..300).collect();
        assert!(detach(&mut short).is_none() && short.len() == 300);
    }
}
