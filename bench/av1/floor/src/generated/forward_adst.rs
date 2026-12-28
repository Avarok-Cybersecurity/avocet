// Written by gen/butterflies.py from the steps of the AV1 specification, 7.13.2; do not edit.
use crate::lanes::{V16, half, rot_near};

#[inline(always)]
pub fn fadst8(x: [V16; 8]) -> [V16; 8] {
    let (t0, t1) = rot_near(x[5].neg(), x[2], 2896, -2896);
    let (t2, t3) = rot_near(x[4], x[3].neg(), 2896, -2896);
    let (t4, t5) = half(x[6], t1);
    let (t6, t7) = half(x[7].neg(), t3);
    let (t8, t9) = half(x[1].neg(), t0);
    let (t10, t11) = half(x[0], t2);
    let (t12, t13) = rot_near(t9, t5, 3784, -1567);
    let (t14, t15) = rot_near(t4, t8, 1567, -3784);
    let (t16, t17) = half(t7, t12);
    let (t18, t19) = half(t11, t13);
    let (t20, t21) = half(t6, t15);
    let (t22, t23) = half(t10, t14);
    let (t24, t25) = rot_near(t17, t19, 3920, -1189);
    let (t26, t27) = rot_near(t21, t23, 3166, -2598);
    let (t28, t29) = rot_near(t16, t18, 1931, -3612);
    let (t30, t31) = rot_near(t20, t22, 401, -4076);
    [t31, t24, t29, t26, t27, t28, t25, t30]
}

#[inline(always)]
pub fn fadst16(x: [V16; 16]) -> [V16; 16] {
    let (t0, t1) = rot_near(x[10], x[5].neg(), 2896, -2896);
    let (t2, t3) = rot_near(x[9].neg(), x[6], 2896, -2896);
    let (t4, t5) = rot_near(x[11].neg(), x[4], 2896, -2896);
    let (t6, t7) = rot_near(x[8], x[7].neg(), 2896, -2896);
    let (t8, t9) = half(x[13].neg(), t1);
    let (t10, t11) = half(x[14], t3);
    let (t12, t13) = half(x[12], t5);
    let (t14, t15) = half(x[15].neg(), t7);
    let (t16, t17) = half(x[2], t0);
    let (t18, t19) = half(x[1].neg(), t2);
    let (t20, t21) = half(x[3].neg(), t4);
    let (t22, t23) = half(x[0], t6);
    let (t24, t25) = rot_near(t17, t9, 3784, -1567);
    let (t26, t27) = rot_near(t21, t13, 3784, -1567);
    let (t28, t29) = rot_near(t8, t16, 1567, -3784);
    let (t30, t31) = rot_near(t12, t20, 1567, -3784);
    let (t32, t33) = half(t11, t24);
    let (t34, t35) = half(t15, t26);
    let (t36, t37) = half(t19, t25);
    let (t38, t39) = half(t23, t27);
    let (t40, t41) = half(t10, t29);
    let (t42, t43) = half(t14, t31);
    let (t44, t45) = half(t18, t28);
    let (t46, t47) = half(t22, t30);
    let (t48, t49) = rot_near(t37, t33, 2276, -3406);
    let (t50, t51) = rot_near(t32, t36, 3406, -2276);
    let (t52, t53) = rot_near(t45, t41, 4017, -799);
    let (t54, t55) = rot_near(t40, t44, 799, -4017);
    let (t56, t57) = half(t35, t48);
    let (t58, t59) = half(t39, t49);
    let (t60, t61) = half(t43, t52);
    let (t62, t63) = half(t47, t53);
    let (t64, t65) = half(t34, t51);
    let (t66, t67) = half(t38, t50);
    let (t68, t69) = half(t42, t55);
    let (t70, t71) = half(t46, t54);
    let (t72, t73) = rot_near(t57, t59, 4052, -601);
    let (t74, t75) = rot_near(t61, t63, 3857, -1380);
    let (t76, t77) = rot_near(t65, t67, 3513, -2106);
    let (t78, t79) = rot_near(t69, t71, 3035, -2751);
    let (t80, t81) = rot_near(t56, t58, 2440, -3290);
    let (t82, t83) = rot_near(t60, t62, 1751, -3703);
    let (t84, t85) = rot_near(t64, t66, 995, -3973);
    let (t86, t87) = rot_near(t68, t70, 201, -4091);
    [
        t87, t72, t85, t74, t83, t76, t81, t78, t79, t80, t77, t82, t75, t84, t73, t86,
    ]
}
