// Guards: `*` through `?.`: reads, writes, `+=`, `++`, `--`, `||=`, `&&=`, bare statements, and value forms
// Known -516.1672: /proc/t06  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t22  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t23  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t24  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t25  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t26  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t27  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t28  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t29  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t30  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t31  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t32  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
/datum/w
	var/v
	var/x
	var/d
	var/datum/w/o
	var/list/l
	var/static/sv
	var/static/n = 4
	var/static/datum/w/s
/datum/w/proc/g(q) as /datum/w
	return src
/proc/mk() as /datum/w
	return new /datum/w
/proc/f()
	return 1
var/gp
var/list/gl
/proc/t01(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.v
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	*a?.v = 1
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	*a?.v += 1
/proc/t04(datum/w/a, datum/w/b, list/l, p, i)
	(*a?.v)++
/proc/t05(datum/w/a, datum/w/b, list/l, p, i)
	--(*a?.v)
/proc/t06(datum/w/a, datum/w/b, list/l, p, i)
	*a?.v ||= 1
/proc/t07(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.o.v
/proc/t08(datum/w/a, datum/w/b, list/l, p, i)
	(*a.o?.v)++
/proc/t09(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o?.v = 1
/proc/t10(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.l[1]
/proc/t11(datum/w/a, datum/w/b, list/l, p, i)
	return -*a?.v
/proc/t12(datum/w/a, datum/w/b, list/l, p, i)
	return (*a?.v)++
/proc/t13(datum/w/a, datum/w/b, list/l, p, i)
	var/r = (*a?.v = 2)
	return r
/proc/t14(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.o::sv
/proc/t15(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.g().v
/proc/t16(datum/w/a, datum/w/b, list/l, p, i)
	*a?.sv = 1
/proc/t17(datum/w/a, datum/w/b, list/l, p, i)
	*a?.v
/proc/t18(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o.v
/proc/t19(datum/w/a, datum/w/b, list/l, p, i)
	*a?.l[1]
/proc/t20(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o::sv
/proc/t21(datum/w/a, datum/w/b, list/l, p, i)
	*a?.g().v
/proc/t22(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o.v ||= 1
/proc/t23(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o?.v ||= 1
/proc/t24(datum/w/a, datum/w/b, list/l, p, i)
	*a?.sv ||= 1
/proc/t25(datum/w/a, datum/w/b, list/l, p, i)
	var/r = (*a?.v ||= 2)
	return r
/proc/t26(datum/w/a, datum/w/b, list/l, p, i)
	var/q = (*a?.v &&= 2) + 1
	return q
/proc/t27(datum/w/a, datum/w/b, list/l, p, i)
	if(*a?.v ||= 2)
		return 1
/proc/t28(datum/w/a, datum/w/b, list/l, p, i)
	return f(*a?.v ||= 2)
/proc/t29(datum/w/a, datum/w/b, list/l, p, i)
	return (*a?.o.v ||= 2)
/proc/t30(datum/w/a, datum/w/b, list/l, p, i)
	return (*a?.o?.v ||= 2)
/proc/t31(datum/w/a, datum/w/b, list/l, p, i)
	return (*a.o?.v &&= 2)
/proc/t32(datum/w/a, datum/w/b, list/l, p, i)
	return (*a?.sv ||= 2)
/proc/t33(datum/w/a, datum/w/b, list/l, p, i)
	*a?.v++
	return 1
/proc/t34(datum/w/a, datum/w/b, list/l, p, i)
	*a?.v--
	return 1
/proc/t35(datum/w/a, datum/w/b, list/l, p, i)
	*++a?.v
	return 1
/proc/t36(datum/w/a, datum/w/b, list/l, p, i)
	*--a?.v
	return 1
/proc/t37(datum/w/a, datum/w/b, list/l, p, i)
	*(a?.v++)
	return 1
/proc/t38(datum/w/a, datum/w/b, list/l, p, i)
	*(a?.o.v--)
	return 1
/proc/t39(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o?.v++
	return 1
/proc/t40(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.o?.v++
/proc/t41(datum/w/a, datum/w/b, list/l, p, i)
	*a?.l[1]++
	return 1
/proc/t42(datum/w/a, datum/w/b, list/l, p, i)
	*l?[1]++
	return 1
/proc/t43(datum/w/a, datum/w/b, list/l, p, i)
	*a?.g().l[1]++
	return 1
/proc/t44(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.g().l[1]++
/proc/t45(datum/w/a, datum/w/b, list/l, p, i)
	*a?.l[1][2]++
	return 1
/proc/t46(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.l[1][2]++
/proc/t47(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o::sv++
	return 1
/proc/t48(datum/w/a, datum/w/b, list/l, p, i)
	*a?.sv++
	return 1
/proc/t49(datum/w/a, datum/w/b, list/l, p, i)
	*a?.g().v++
	return 1
/proc/t50(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.g().v++
/proc/t51(datum/w/a, datum/w/b, list/l, p, i)
	*(a?.v)
	return 1
/proc/t52(datum/w/a, datum/w/b, list/l, p, i)
	(*a?.v++)
	return 1
/proc/t53(datum/w/a, datum/w/b, list/l, p, i)
	*((a?.v++))
	return 1
/proc/t54(datum/w/a, datum/w/b, list/l, p, i)
	return *--a?.v
/proc/t55(datum/w/a, datum/w/b, list/l, p, i)
	*++a?.v = 1
/proc/t56(datum/w/a, datum/w/b, list/l, p, i)
	*a?.v++ = 1
/proc/t57(datum/w/a, datum/w/b, list/l, p, i)
	return (*a?.v++ = 1)
/proc/t58(datum/w/a, datum/w/b, list/l, p, i)
	*(a?.v++) = 1
/proc/t59(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o?.v++ = 1
/proc/t60(datum/w/a, datum/w/b, list/l, p, i)
	*a?.l[1]++ = 1
/proc/t61(datum/w/a, datum/w/b, list/l, p, i)
	return (*(a?.v++) = 1)
/proc/t62(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o::v++
	return 1
/proc/t63(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.o::v++
/proc/t64(datum/w/a, datum/w/b, list/l, p, i)
	*(a?.o::v++)
	return 1
/proc/t65(datum/w/a, datum/w/b, list/l, p, i)
	*(a?.o::v)
	return 1
/proc/t66(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o::v++ = 1
/proc/t67(datum/w/a, datum/w/b, list/l, p, i)
	*++(a?.v) = 1
/proc/t68(datum/w/a, datum/w/b, list/l, p, i)
	*(a?.v)++ = 1
/proc/t69(datum/w/a, datum/w/b, list/l, p, i)
	return (*++(a?.v) = 1)
/proc/t70(datum/w/a, datum/w/b, list/l, p, i)
	return (*(a?.v)++ = 1)
/proc/t71(datum/w/a, datum/w/b, list/l, p, i)
	*++(a?.v)
	return 1
/proc/t72(datum/w/a, datum/w/b, list/l, p, i)
	*(a?.v)++
	return 1
/proc/t73(datum/w/a, datum/w/b, list/l, p, i)
	return *(a?.v)++
/proc/t74(datum/w/a, datum/w/b, list/l, p, i)
	return *(*a?.v)
/proc/t75(datum/w/a, datum/w/b, list/l, p, i)
	*(*a?.v)
	return 1
/proc/t76(datum/w/a, datum/w/b, list/l, p, i)
	return *(*a?.o.v)
/proc/t77(datum/w/a, datum/w/b, list/l, p, i)
	return *(*a?.sv)
// Guards: `*` through `?.` on calls, fields of call results, list elements, and `*a?.X++` from 516.1668
// Builds: 516.1668-
// Known -516.1672: /proc/t05  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t16  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t17  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t18  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t19  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t34  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t35  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t36  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t40  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t41  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t42  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t43  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t44  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t45  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t51  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t54  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t62  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t66  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
// Known -516.1672: /proc/t68  before 516.1673, DreamMaker omits the `null` tests of safe `||=` and `&&=` (and orders the cache restore differently with `*`), whereas dmasm keeps them
/datum/w
	var/v
	var/x
	var/d
	var/datum/w/o
	var/list/l
	var/static/sv
	var/static/n = 4
	var/static/datum/w/s
/datum/w/proc/g(q) as /datum/w
	return src
/proc/mk() as /datum/w
	return new /datum/w
/proc/f()
	return 1
var/gp
var/list/gl
/proc/t01(datum/w/a, datum/w/b, list/l, p, i)
	(*a?.l[1])++
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	(*a?.g().v)++
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	*a?.g().v += 1
/proc/t04(datum/w/a, datum/w/b, list/l, p, i)
	return (*a?.g().v)++
/proc/t05(datum/w/a, datum/w/b, list/l, p, i)
	*a?.g().v ||= 1
/proc/t06(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.g()
/proc/t07(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.o.g()
/proc/t08(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.o?.g()
/proc/t09(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.g()?.g()
/proc/t10(datum/w/a, datum/w/b, list/l, p, i)
	return -*a?.g()
/proc/t11(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.g(i)
/proc/t12(datum/w/a, datum/w/b, list/l, p, i)
	return *a.o?.g()
/datum/w/proc/m13()
	return *src?.g()
/proc/t14(datum/w/a, datum/w/b, list/l, p, i)
	*a?.g() = 1
/proc/t15(datum/w/a, datum/w/b, list/l, p, i)
	*a?.g() += 1
/proc/t16(datum/w/a, datum/w/b, list/l, p, i)
	*a?.l[1] ||= 1
/proc/t17(datum/w/a, datum/w/b, list/l, p, i)
	*a?.l[1] &&= 1
/proc/t18(datum/w/a, datum/w/b, list/l, p, i)
	var/r = (*a?.l[1] ||= 2)
	return r
/proc/t19(datum/w/a, datum/w/b, list/l, p, i)
	return (*a?.l[1] &&= 2)
/proc/t20(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.l[1][2]
/proc/t21(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.o.l[1][2]
/proc/t22(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.g().l[1]
/proc/t23(datum/w/a, datum/w/b, list/l, p, i)
	*a?.l[1][2] += 1
/proc/t24(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.v++
/proc/t25(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.o.v++
/proc/t26(datum/w/a, datum/w/b, list/l, p, i)
	return *a.o?.v--
/proc/t27(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.o::sv++
/proc/t28(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.sv++
/proc/t29(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.l[1]++
/proc/t30(datum/w/a, datum/w/b, list/l, p, i)
	return *l?[1]++
/proc/t31(datum/w/a, datum/w/b, list/l, p, i)
	return *a?[1]++
/proc/t32(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.o.o.v++
/proc/t33(datum/w/a, datum/w/b, list/l, p, i)
	return *a.o?.o.v--
/proc/t34(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o::sv ||= 1
/proc/t35(datum/w/a, datum/w/b, list/l, p, i)
	return (*a?.o::sv ||= 2)
/proc/t36(datum/w/a, datum/w/b, list/l, p, i)
	return (*a?.g().v ||= 2)
/proc/t37(datum/w/a, datum/w/b, list/l, p, i)
	*a?.v++ += 1
/proc/t38(datum/w/a, datum/w/b, list/l, p, i)
	*++a?.v += 1
/proc/t39(datum/w/a, datum/w/b, list/l, p, i)
	return (*a?.v++ += 1)
/proc/t40(datum/w/a, datum/w/b, list/l, p, i)
	*a?.v++ ||= 1
/proc/t41(datum/w/a, datum/w/b, list/l, p, i)
	*a?.v++ &&= 1
/proc/t42(datum/w/a, datum/w/b, list/l, p, i)
	*++a?.v ||= 1
/proc/t43(datum/w/a, datum/w/b, list/l, p, i)
	return (*a?.v++ ||= 1)
/proc/t44(datum/w/a, datum/w/b, list/l, p, i)
	*a?.v++ ||= l[1]
/proc/t45(datum/w/a, datum/w/b, list/l, p, i)
	return (*a?.v++ ||= l[1])
/proc/t46(datum/w/a, datum/w/b, list/l, p, i)
	(*a?.v++)++
/proc/t47(datum/w/a, datum/w/b, list/l, p, i)
	return (*a?.v++)++
/proc/t48(datum/w/a, datum/w/b, list/l, p, i)
	(*++a?.v)++
/proc/t49(datum/w/a, datum/w/b, list/l, p, i)
	return (*++a?.v)++
/proc/t50(datum/w/a, datum/w/b, list/l, p, i)
	*a?.l[1]++ += 1
/proc/t51(datum/w/a, datum/w/b, list/l, p, i)
	*a?.l[1]++ ||= 1
/proc/t52(datum/w/a, datum/w/b, list/l, p, i)
	(*a?.l[1]++)++
/proc/t53(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o?.v++ += 1
/proc/t54(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o?.v++ ||= 1
/proc/t55(datum/w/a, datum/w/b, list/l, p, i)
	(*a?.o?.v++)++
/proc/t56(datum/w/a, datum/w/b, list/l, p, i)
	*a?.g().v++ = 1
/proc/t57(datum/w/a, datum/w/b, list/l, p, i)
	*a?.g().v++ += 1
/proc/t58(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o::sv++ = 1
/proc/t59(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o::sv++ += 1
/proc/t60(datum/w/a, datum/w/b, list/l, p, i)
	*l?[1]++ = 1
/proc/t61(datum/w/a, datum/w/b, list/l, p, i)
	*l?[1]++ += 1
/proc/t62(datum/w/a, datum/w/b, list/l, p, i)
	*l?[1]++ ||= 1
/proc/t63(datum/w/a, datum/w/b, list/l, p, i)
	(*l?[1]++)++
/proc/t64(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o::v++ += 1
/proc/t65(datum/w/a, datum/w/b, list/l, p, i)
	*(a?.v)++ += 1
/proc/t66(datum/w/a, datum/w/b, list/l, p, i)
	*(a?.v)++ ||= 1
/proc/t67(datum/w/a, datum/w/b, list/l, p, i)
	(*(a?.v)++)++
/proc/t68(datum/w/a, datum/w/b, list/l, p, i)
	return (*(*a?.v) ||= 2)
/proc/t69(datum/w/a, datum/w/b, list/l, p, i)
	*(*a?.v) += 2
/proc/t70(datum/w/a, datum/w/b, list/l, p, i)
	return (*(*a?.v) += 2)
/proc/t71(datum/w/a, datum/w/b, list/l, p, i)
	(*(*a?.v))++
/proc/t72(datum/w/a, datum/w/b, list/l, p, i)
	return (*(*a?.v))++
/proc/t73(datum/w/a, datum/w/b, list/l, p, i)
	return *(*a?.l[1])
/proc/t74(datum/w/a, datum/w/b, list/l, p, i)
	return *(*a?.o::v)
/proc/t75(datum/w/a, datum/w/b, list/l, p, i)
	return *(*a?.o::sv)
/proc/t76(datum/w/a, datum/w/b, list/l, p, i)
	return *(*(*a?.v))
/proc/t77(datum/w/a, datum/w/b, list/l, p, i)
	return *(*a?.g().v)
/proc/t78(datum/w/a, datum/w/b, list/l, p, i)
	return *(*a?.g())
/proc/t79(datum/w/a, datum/w/b, list/l, p, i)
	return *(*a?.v++)
/proc/t80(datum/w/a, datum/w/b, list/l, p, i)
	return *(*(a?.v)++)
/proc/t81(datum/w/a, datum/w/b, list/l, p, i)
	return *(*++(a?.v))
/proc/t82(datum/w/a, datum/w/b, list/l, p, i)
	*(*(a?.v)++)
	return 1
/proc/t83(datum/w/a, datum/w/b, list/l, p, i)
	*(*++(a?.v))
	return 1
// Guards: `*` assigned through `?.` on a `::` static, a call result's field, or a list element before 516.1668
// Builds: -516.1667
/datum/w
	var/v
	var/x
	var/d
	var/datum/w/o
	var/list/l
	var/static/sv
	var/static/n = 4
	var/static/datum/w/s
/datum/w/proc/g(q) as /datum/w
	return src
/proc/mk() as /datum/w
	return new /datum/w
/proc/f()
	return 1
var/gp
var/list/gl
/proc/t01(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o::sv = 1
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	*a?.g().v = 1
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	*a?.l[1] = 1
/proc/t04(datum/w/a, datum/w/b, list/l, p, i)
	var/r = (*a?.l[1] = 2)
	return r
/proc/t05(datum/w/a, datum/w/b, list/l, p, i)
	*(*a?.v) = 2
/proc/t06(datum/w/a, datum/w/b, list/l, p, i)
	return (*(*a?.v) = 2)
// Guards: `*` assigned through `?.` on a `::` static, a call result's field, a list element, or a nested dereference from 516.1673
// Builds: 516.1673-
/datum/w
	var/v
	var/x
	var/d
	var/datum/w/o
	var/list/l
	var/static/sv
	var/static/n = 4
	var/static/datum/w/s
/datum/w/proc/g(q) as /datum/w
	return src
/proc/mk() as /datum/w
	return new /datum/w
/proc/f()
	return 1
var/gp
var/list/gl
/proc/t01(datum/w/a, datum/w/b, list/l, p, i)
	*a?.o::sv = 1
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	*a?.g().v = 1
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	*a?.l[1] = 1
/proc/t04(datum/w/a, datum/w/b, list/l, p, i)
	var/r = (*a?.l[1] = 2)
	return r
/proc/t05(datum/w/a, datum/w/b, list/l, p, i)
	*(*a?.v) = 2
/proc/t06(datum/w/a, datum/w/b, list/l, p, i)
	return (*(*a?.v) = 2)
/proc/t07(datum/w/a, datum/w/b, list/l, p, i)
	*(*a?.o.v) = 2
/proc/t08(datum/w/a, datum/w/b, list/l, p, i)
	*(*a?.sv) = 2
/proc/t09(datum/w/a, datum/w/b, list/l, p, i)
	*(*a?.l[1]) = 2
/proc/t10(datum/w/a, datum/w/b, list/l, p, i)
	return (*(*a?.l[1]) = 2)
/proc/t11(datum/w/a, datum/w/b, list/l, p, i)
	*(*a?.o::v) = 2
/proc/t12(datum/w/a, datum/w/b, list/l, p, i)
	*(*a?.o::sv) = 2
/proc/t13(datum/w/a, datum/w/b, list/l, p, i)
	*(*(*a?.v)) = 2
/proc/t14(datum/w/a, datum/w/b, list/l, p, i)
	return (*(*(*a?.v)) = 2)
/proc/t15(datum/w/a, datum/w/b, list/l, p, i)
	*(*a?.g().v) = 2
/proc/t16(datum/w/a, datum/w/b, list/l, p, i)
	*(*a?.g()) = 2
/proc/t17(datum/w/a, datum/w/b, list/l, p, i)
	*(*a?.v++) = 2
/proc/t18(datum/w/a, datum/w/b, list/l, p, i)
	return (*(*a?.v++) = 2)
/proc/t19(datum/w/a, datum/w/b, list/l, p, i)
	*(*(a?.v)++) = 2
/proc/t20(datum/w/a, datum/w/b, list/l, p, i)
	*(*++(a?.v)) = 2
/proc/t21(datum/w/a, datum/w/b, list/l, p, i)
	return (*(*(a?.v)++) = 2)
/proc/t22(datum/w/a, datum/w/b, list/l, p, i)
	return (*(*++(a?.v)) = 2)
