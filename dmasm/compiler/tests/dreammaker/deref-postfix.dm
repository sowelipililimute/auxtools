// Guards: unary operators under `*`: prefix operators and postfix `++`/`--` on variables, fields, statics, list elements, and calls, with and without parentheses
// Known -516.1667: /proc/t55  before 516.1668, dmasm emits `GetVar cache = arg(0); *cache["v"]` where DreamMaker emits `GetVar arg(0); SetVar cache; GetVar *cache["v"]`, which runs the same way
// Known -516.1667: /proc/t56  before 516.1668, dmasm emits `GetVar cache = arg(0); cache = cache["o"]; *cache["v"]` where DreamMaker emits `GetVar arg(0); SetVar cache; GetVar cache = cache["o"]; *cache["v"]`, which runs the same way
// Known -516.1667: /proc/t57  before 516.1668, dmasm emits `GetVar cache = arg(0); *cache["v"]` where DreamMaker emits `GetVar arg(0); SetVar cache; PushCache; PopCache; GetVar *cache["v"]`, which runs the same way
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
	return *p++
/proc/t02(datum/w/a, datum/w/b, list/l, p, i)
	return *p--
/proc/t03(datum/w/a, datum/w/b, list/l, p, i)
	*p++
/proc/t04(datum/w/a, datum/w/b, list/l, p, i)
	var/v = *p++
	return v
/proc/t05(datum/w/a, datum/w/b, list/l, p, i)
	return *a.v++
/proc/t06(datum/w/a, datum/w/b, list/l, p, i)
	return *a.o.v--
/proc/t07(datum/w/a, datum/w/b, list/l, p, i)
	return *l[1]++
/proc/t08(datum/w/a, datum/w/b, list/l, p, i)
	*l[1]--
/proc/t09(datum/w/a, datum/w/b, list/l, p, i)
	return *gp++
/proc/t10(datum/w/a, datum/w/b, list/l, p, i)
	return *a::sv++
/proc/t11(datum/w/a, datum/w/b, list/l, p, i)
	return -*p++
/proc/t12(datum/w/a, datum/w/b, list/l, p, i)
	return *(p++)
/proc/t13(datum/w/a, datum/w/b, list/l, p, i)
	(*p)++
/proc/t14(datum/w/a, datum/w/b, list/l, p, i)
	return *a.sv++
/proc/t15(datum/w/a, datum/w/b, list/l, p, i)
	return *(*p++)
/proc/t16(datum/w/a, datum/w/b, list/l, p, i)
	return *l[1][2]++
/datum/w/proc/m17()
	return *sv++
/datum/w/proc/m18()
	return *src.v++
/datum/w/proc/m19()
	return *v--
/proc/t20(datum/w/a, datum/w/b, list/l, p, i)
	return *a.g().v++
/proc/t21(datum/w/a, datum/w/b, list/l, p, i)
	return *l[1].v++
/proc/t22(datum/w/a, datum/w/b, list/l, p, i)
	return *mk().v++
/proc/t23(datum/w/a, datum/w/b, list/l, p, i)
	return *a::s.v++
/proc/t24(datum/w/a, datum/w/b, list/l, p, i)
	return *a.o.g().v++
/proc/t25(datum/w/a, datum/w/b, list/l, p, i)
	return *a.g().o.v++
/datum/w/proc/m26()
	return *o.g().v--
/proc/t27(datum/w/a, datum/w/b, list/l, p, i)
	return *(p)++
/proc/t28(datum/w/a, datum/w/b, list/l, p, i)
	return *((p))++
/proc/t29(datum/w/a, datum/w/b, list/l, p, i)
	return *(a.v)++
/proc/t30(datum/w/a, datum/w/b, list/l, p, i)
	return *(a).v++
/proc/t31(datum/w/a, datum/w/b, list/l, p, i)
	return *(a.o).v++
/proc/t32(datum/w/a, datum/w/b, list/l, p, i)
	return *(a.o.v)--
/proc/t33(datum/w/a, datum/w/b, list/l, p, i)
	return *(a::sv)++
/proc/t34(datum/w/a, datum/w/b, list/l, p, i)
	return *(l[1])++
/proc/t35(datum/w/a, datum/w/b, list/l, p, i)
	var/q = *a.g().v++
	return q
/proc/t36(datum/w/a, datum/w/b, list/l, p, i)
	return *++p
/proc/t37(datum/w/a, datum/w/b, list/l, p, i)
	return *--p
/proc/t38(datum/w/a, datum/w/b, list/l, p, i)
	return *-p
/proc/t39(datum/w/a, datum/w/b, list/l, p, i)
	return *!p
/proc/t40(datum/w/a, datum/w/b, list/l, p, i)
	return *~p
/proc/t41(datum/w/a, datum/w/b, list/l, p, i)
	return *++a.v
/proc/t42(datum/w/a, datum/w/b, list/l, p, i)
	return *--l[1]
/proc/t43(datum/w/a, datum/w/b, list/l, p, i)
	return *++a::sv
/proc/t44(datum/w/a, datum/w/b, list/l, p, i)
	return *-a.v
/proc/t45(datum/w/a, datum/w/b, list/l, p, i)
	return *(-p)
/proc/t46(datum/w/a, datum/w/b, list/l, p, i)
	return *(++p)
/proc/t47(datum/w/a, datum/w/b, list/l, p, i)
	return *(a.v--)
/proc/t48(datum/w/a, datum/w/b, list/l, p, i)
	return *(l[1]++)
/proc/t49(datum/w/a, datum/w/b, list/l, p, i)
	return *-(-p)
/proc/t50(datum/w/a, datum/w/b, list/l, p, i)
	return *-*p
/proc/t51(datum/w/a, datum/w/b, list/l, p, i)
	return *++a?.v
/proc/t52(datum/w/a, datum/w/b, list/l, p, i)
	return *(a?.v++)
/proc/t53(datum/w/a, datum/w/b, list/l, p, i)
	return *(a?.o.v--)
/proc/t54(datum/w/a, datum/w/b, list/l, p, i)
	return *a?.v++
/proc/t55(datum/w/a, datum/w/b, list/l, p, i)
	return *-a?.v
/proc/t56(datum/w/a, datum/w/b, list/l, p, i)
	return *!a?.o.v
/proc/t57(datum/w/a, datum/w/b, list/l, p, i)
	return *-++a?.v
// Guards: Dropping both operators in `*(-p)++` before 516.1668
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
	return *(-p)++
