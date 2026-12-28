// Written by gen/butterflies.py from the steps of the AV1 specification, 7.13.2; do not edit.
use crate::lanes::{V16, half, rot};

#[inline(always)]
pub fn idct4(x: [V16; 4]) -> [V16; 4] {
    let (t0, t1) = rot(x[0], x[2], 2896, 2896);
    let (t2, t3) = rot(x[1], x[3], 1567, 3784);
    let (t4, t5) = half(t1, t3);
    let (t6, t7) = half(t0, t2);
    [t4, t6, t7, t5]
}

#[inline(always)]
pub fn idct8(x: [V16; 8]) -> [V16; 8] {
    let (t0, t1) = rot(x[1], x[7], 799, 4017);
    let (t2, t3) = rot(x[5], x[3], 3406, 2276);
    let (t4, t5) = rot(x[0], x[4], 2896, 2896);
    let (t6, t7) = rot(x[2], x[6], 1567, 3784);
    let (t8, t9) = half(t0, t2);
    let (t10, t11) = half(t1, t3);
    let (t12, t13) = half(t5, t7);
    let (t14, t15) = half(t4, t6);
    let (t16, t17) = rot(t11, t9, 2896, 2896);
    let (t18, t19) = half(t12, t10);
    let (t20, t21) = half(t14, t17);
    let (t22, t23) = half(t15, t16);
    let (t24, t25) = half(t13, t8);
    [t18, t20, t22, t24, t25, t23, t21, t19]
}

#[inline(always)]
pub fn idct16(x: [V16; 16]) -> [V16; 16] {
    let (t0, t1) = rot(x[1], x[15], 401, 4076);
    let (t2, t3) = rot(x[9], x[7], 3166, 2598);
    let (t4, t5) = rot(x[5], x[11], 1931, 3612);
    let (t6, t7) = rot(x[13], x[3], 3920, 1189);
    let (t8, t9) = rot(x[2], x[14], 799, 4017);
    let (t10, t11) = rot(x[10], x[6], 3406, 2276);
    let (t12, t13) = half(t0, t2);
    let (t14, t15) = half(t6, t4);
    let (t16, t17) = half(t7, t5);
    let (t18, t19) = half(t1, t3);
    let (t20, t21) = rot(x[0], x[8], 2896, 2896);
    let (t22, t23) = rot(x[4], x[12], 1567, 3784);
    let (t24, t25) = half(t8, t10);
    let (t26, t27) = half(t9, t11);
    let (t28, t29) = rot(t19, t13, 1567, 3784);
    let (t30, t31) = rot(t17, t15, -3784, 1567);
    let (t32, t33) = half(t21, t23);
    let (t34, t35) = half(t20, t22);
    let (t36, t37) = rot(t27, t25, 2896, 2896);
    let (t38, t39) = half(t12, t14);
    let (t40, t41) = half(t28, t30);
    let (t42, t43) = half(t18, t16);
    let (t44, t45) = half(t29, t31);
    let (t46, t47) = half(t32, t26);
    let (t48, t49) = half(t34, t37);
    let (t50, t51) = half(t35, t36);
    let (t52, t53) = half(t33, t24);
    let (t54, t55) = rot(t45, t41, 2896, 2896);
    let (t56, t57) = rot(t43, t39, 2896, 2896);
    let (t58, t59) = half(t46, t42);
    let (t60, t61) = half(t48, t44);
    let (t62, t63) = half(t50, t55);
    let (t64, t65) = half(t52, t57);
    let (t66, t67) = half(t53, t56);
    let (t68, t69) = half(t51, t54);
    let (t70, t71) = half(t49, t40);
    let (t72, t73) = half(t47, t38);
    [
        t58, t60, t62, t64, t66, t68, t70, t72, t73, t71, t69, t67, t65, t63, t61, t59,
    ]
}
