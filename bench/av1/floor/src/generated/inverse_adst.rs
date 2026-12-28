// Written by gen/butterflies.py from the steps of the AV1 specification, 7.13.2; do not edit.
use crate::lanes::{V16, half, rot};

#[inline(always)]
pub fn iadst8(x: [V16; 8]) -> [V16; 8] {
    let (t0, t1) = rot(x[7], x[0], 401, 4076);
    let (t2, t3) = rot(x[5], x[2], 1931, 3612);
    let (t4, t5) = rot(x[3], x[4], 3166, 2598);
    let (t6, t7) = rot(x[1], x[6], 3920, 1189);
    let (t8, t9) = half(t1, t5);
    let (t10, t11) = half(t0, t4);
    let (t12, t13) = half(t3, t7);
    let (t14, t15) = half(t2, t6);
    let (t16, t17) = rot(t9, t11, 1567, 3784);
    let (t18, t19) = rot(t15, t13, 3784, 1567);
    let (t20, t21) = half(t8, t12);
    let (t22, t23) = half(t17, t18);
    let (t24, t25) = half(t10, t14);
    let (t26, t27) = half(t16, t19);
    let (t28, t29) = rot(t21, t25, 2896, 2896);
    let (t30, t31) = rot(t23, t27, 2896, 2896);
    [t20, t22.neg(), t31, t29.neg(), t28, t30.neg(), t26, t24.neg()]
}

#[inline(always)]
pub fn iadst16(x: [V16; 16]) -> [V16; 16] {
    let (t0, t1) = rot(x[15], x[0], 201, 4091);
    let (t2, t3) = rot(x[13], x[2], 995, 3973);
    let (t4, t5) = rot(x[11], x[4], 1751, 3703);
    let (t6, t7) = rot(x[9], x[6], 2440, 3290);
    let (t8, t9) = rot(x[7], x[8], 3035, 2751);
    let (t10, t11) = rot(x[5], x[10], 3513, 2106);
    let (t12, t13) = rot(x[3], x[12], 3857, 1380);
    let (t14, t15) = rot(x[1], x[14], 4052, 601);
    let (t16, t17) = half(t1, t9);
    let (t18, t19) = half(t0, t8);
    let (t20, t21) = half(t3, t11);
    let (t22, t23) = half(t2, t10);
    let (t24, t25) = half(t5, t13);
    let (t26, t27) = half(t4, t12);
    let (t28, t29) = half(t7, t15);
    let (t30, t31) = half(t6, t14);
    let (t32, t33) = rot(t17, t19, 799, 4017);
    let (t34, t35) = rot(t27, t25, 4017, 799);
    let (t36, t37) = rot(t21, t23, 3406, 2276);
    let (t38, t39) = rot(t31, t29, 2276, 3406);
    let (t40, t41) = half(t16, t24);
    let (t42, t43) = half(t33, t34);
    let (t44, t45) = half(t18, t26);
    let (t46, t47) = half(t32, t35);
    let (t48, t49) = half(t20, t28);
    let (t50, t51) = half(t37, t38);
    let (t52, t53) = half(t22, t30);
    let (t54, t55) = half(t36, t39);
    let (t56, t57) = rot(t41, t45, 1567, 3784);
    let (t58, t59) = rot(t43, t47, 1567, 3784);
    let (t60, t61) = rot(t53, t49, 3784, 1567);
    let (t62, t63) = rot(t55, t51, 3784, 1567);
    let (t64, t65) = half(t40, t48);
    let (t66, t67) = half(t57, t60);
    let (t68, t69) = half(t42, t50);
    let (t70, t71) = half(t59, t62);
    let (t72, t73) = half(t44, t52);
    let (t74, t75) = half(t56, t61);
    let (t76, t77) = half(t46, t54);
    let (t78, t79) = half(t58, t63);
    let (t80, t81) = rot(t65, t73, 2896, 2896);
    let (t82, t83) = rot(t67, t75, 2896, 2896);
    let (t84, t85) = rot(t69, t77, 2896, 2896);
    let (t86, t87) = rot(t71, t79, 2896, 2896);
    [
        t64,
        t68.neg(),
        t70,
        t66.neg(),
        t83,
        t87.neg(),
        t85,
        t81.neg(),
        t80,
        t84.neg(),
        t86,
        t82.neg(),
        t74,
        t78.neg(),
        t76,
        t72.neg(),
    ]
}
