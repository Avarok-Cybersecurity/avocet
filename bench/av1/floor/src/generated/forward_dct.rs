// Written by gen/butterflies.py from the steps of the AV1 specification, 7.13.2; do not edit.
use crate::lanes::{V16, half, rot_near};

#[inline(always)]
pub fn fdct4(x: [V16; 4]) -> [V16; 4] {
    let (t0, t1) = half(x[1], x[2]);
    let (t2, t3) = half(x[0], x[3]);
    let (t4, t5) = rot_near(t1, t3, 1567, -3784);
    let (t6, t7) = rot_near(t0, t2, 2896, -2896);
    [t6, t4, t7, t5]
}

#[inline(always)]
pub fn fdct8(x: [V16; 8]) -> [V16; 8] {
    let (t0, t1) = half(x[3], x[4]);
    let (t2, t3) = half(x[2], x[5]);
    let (t4, t5) = half(x[1], x[6]);
    let (t6, t7) = half(x[0], x[7]);
    let (t8, t9) = rot_near(t3, t5, 2896, -2896);
    let (t10, t11) = half(t4, t2);
    let (t12, t13) = half(t6, t0);
    let (t14, t15) = half(t7, t8);
    let (t16, t17) = half(t1, t9);
    let (t18, t19) = rot_near(t11, t13, 1567, -3784);
    let (t20, t21) = rot_near(t10, t12, 2896, -2896);
    let (t22, t23) = rot_near(t17, t15, 3406, -2276);
    let (t24, t25) = rot_near(t16, t14, 799, -4017);
    [t20, t24, t18, t23, t21, t22, t19, t25]
}

#[inline(always)]
pub fn fdct16(x: [V16; 16]) -> [V16; 16] {
    let (t0, t1) = half(x[7], x[8]);
    let (t2, t3) = half(x[6], x[9]);
    let (t4, t5) = half(x[5], x[10]);
    let (t6, t7) = half(x[4], x[11]);
    let (t8, t9) = half(x[3], x[12]);
    let (t10, t11) = half(x[2], x[13]);
    let (t12, t13) = half(x[1], x[14]);
    let (t14, t15) = half(x[0], x[15]);
    let (t16, t17) = rot_near(t7, t9, 2896, -2896);
    let (t18, t19) = rot_near(t5, t11, 2896, -2896);
    let (t20, t21) = half(t8, t6);
    let (t22, t23) = half(t10, t4);
    let (t24, t25) = half(t12, t2);
    let (t26, t27) = half(t14, t0);
    let (t28, t29) = half(t13, t18);
    let (t30, t31) = half(t15, t16);
    let (t32, t33) = half(t3, t19);
    let (t34, t35) = half(t1, t17);
    let (t36, t37) = rot_near(t23, t25, 2896, -2896);
    let (t38, t39) = half(t24, t22);
    let (t40, t41) = half(t26, t20);
    let (t42, t43) = rot_near(t33, t29, -3784, -1567);
    let (t44, t45) = rot_near(t32, t28, 1567, -3784);
    let (t46, t47) = half(t27, t36);
    let (t48, t49) = half(t21, t37);
    let (t50, t51) = rot_near(t39, t41, 1567, -3784);
    let (t52, t53) = rot_near(t38, t40, 2896, -2896);
    let (t54, t55) = half(t30, t44);
    let (t56, t57) = half(t31, t42);
    let (t58, t59) = half(t35, t43);
    let (t60, t61) = half(t34, t45);
    let (t62, t63) = rot_near(t49, t47, 3406, -2276);
    let (t64, t65) = rot_near(t48, t46, 799, -4017);
    let (t66, t67) = rot_near(t58, t56, 3920, -1189);
    let (t68, t69) = rot_near(t59, t57, 1931, -3612);
    let (t70, t71) = rot_near(t61, t55, 3166, -2598);
    let (t72, t73) = rot_near(t60, t54, 401, -4076);
    [
        t52, t72, t64, t67, t50, t68, t63, t71, t53, t70, t62, t69, t51, t66, t65, t73,
    ]
}
