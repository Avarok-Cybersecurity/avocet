//! The reference buffer: picture numbers (8.2.4.1), RefPicList0 initialisation for P slices
//! (8.2.4.2.1) and the sliding window (8.2.5.3), across frame_num wrapping.

use avocet_core::frame::dpb::frame_num_wrap;
use avocet_core::frame::{Dpb, Picture, RefPicture};
use avocet_core::params::Geometry;

fn pic(frame_num: u32) -> RefPicture {
    let p = Picture::new(&Geometry::new(16, 16).expect("geometry"));
    RefPicture::new(&p, frame_num, frame_num + 100)
}

fn list(dpb: &Dpb, current: u32) -> Vec<u32> {
    dpb.list0(current).iter().map(|r| r.frame_num).collect()
}

#[test]
fn frame_num_wrap_follows_8_27() {
    assert_eq!(frame_num_wrap(3, 5, 16), 3);
    assert_eq!(frame_num_wrap(5, 5, 16), 5);
    assert_eq!(frame_num_wrap(14, 2, 16), -2);
}

#[test]
fn list0_descends_by_pic_num_across_the_wrap() {
    let mut dpb = Dpb::new(5, 4);
    for f in [13, 14, 15, 0, 1] {
        assert!(dpb.insert(pic(f)).is_none());
    }
    assert_eq!(list(&dpb, 2), [1, 0, 15, 14, 13]);
}

#[test]
fn sliding_window_drops_the_smallest_frame_num_wrap() {
    let mut dpb = Dpb::new(3, 4);
    for f in [14, 15, 0] {
        dpb.insert(pic(f));
    }
    let gone = dpb.insert(pic(1)).expect("the buffer was full");
    assert_eq!(gone.frame_num, 14, "the oldest frame leaves, not the smallest FrameNum");
    assert_eq!(list(&dpb, 2), [1, 0, 15]);
    let gone = dpb.insert(pic(2)).expect("full");
    assert_eq!(gone.frame_num, 15);
    assert_eq!(dpb.clear().len(), 3);
    assert!(dpb.is_empty());
}
