// Guards: when no definition names /atom or /image, DreamMaker visits /image before /atom under /datum, so a declaration under /atom is found after one on /mutable_appearance
/turf/zt01/var/static/v01 = 1
/mutable_appearance/var/v01 = 2
/proc/t01()
	var/x
	return x:v01
/zr02
	parent_type = /image
	var/v02 = 1
/zq02
	parent_type = /obj
	var/static/v02 = 2
/proc/t02()
	var/x
	return x:v02
