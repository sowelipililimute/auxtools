/obj/lamp
	icon = 'lamp.dmi'
	icon_state = "on"
	mouse_over_pointer = 'lamp.dmi'
	mouse_drag_pointer = 'lamp.dmi'
	mouse_drop_pointer = 'lamp.dmi'

/obj/lamp_holder

/datum/player
	var/sound_file = 'beep.wav'

/obj/crate
	icon = 'crate.dmi'

var/obj/lamp/placed_lamp
var/obj/lamp_holder/lamp_holder
var/obj/lamp_holder/nested_lamp_holder
var/obj/crate/placed_crate

var/held_lamp_icon = 'lamp.dmi'
var/obj/held_lamp

/proc/make_lamps()
	placed_lamp = new
	lamp_holder = new
	lamp_holder.overlays += image('lamp.dmi', "off")
	lamp_holder.underlays += image('lamp.dmi', "on")
	nested_lamp_holder = new
	var/image/nested = image(null)
	nested.overlays += image('lamp.dmi', "off")
	nested.underlays += image('lamp.dmi', "on")
	nested_lamp_holder.overlays += nested
	return "made"

/proc/make_crate()
	placed_crate = new
	held_lamp = new
	held_lamp.icon = held_lamp_icon
	return "made"

/proc/lamp_states()
	return jointext(icon_states('lamp.dmi'), ",")

/proc/states_of(thing)
	return jointext(icon_states(thing), ",")

/proc/new_lamp_states()
	var/obj/lamp/lamp = new
	return states_of(lamp.icon)

/proc/overlay_states()
	var/image/overlay = lamp_holder.overlays[1]
	return states_of(overlay.icon)

/proc/underlay_states()
	var/image/underlay = lamp_holder.underlays[1]
	return states_of(underlay.icon)

/proc/nested_overlay_states()
	var/image/outer = nested_lamp_holder.overlays[1]
	var/image/inner = outer.overlays[1]
	return states_of(inner.icon)

/proc/nested_underlay_states()
	var/image/outer = nested_lamp_holder.overlays[1]
	var/image/inner = outer.underlays[1]
	return states_of(inner.icon)

/proc/beep_ref()
	return "\ref['beep.wav']"

/proc/default_sound_ref()
	var/datum/player/player = new
	return "\ref[player.sound_file]"

/proc/lamp_ref()
	return "\ref['lamp.dmi']"

/proc/crate_ref()
	return "\ref['crate.dmi']"

/mob/lamp_chooser/verb/choose_lamp_state(state in icon_states('lamp.dmi'))
	return state

var/list/many_appearances

/proc/make_many_appearances()
	many_appearances = list()
	for(var/i in 1 to 66000)
		var/obj/thing = new
		thing.name = "thing [i]"
		many_appearances += thing
	return "made"

/obj/dedup_cached_a
	name = "dedup_cached"
	icon = 'crate.dmi'

/obj/dedup_cached_b
	name = "dedup_cached"
	icon = 'lamp.dmi'

/obj/dedup_cache_only_a
	name = "dedup_cache_only"
	icon = 'crate.dmi'

/obj/dedup_cache_only_b
	name = "dedup_cache_only"
	icon = 'lamp.dmi'

var/obj/dedup_obj_a
var/obj/dedup_obj_b
var/mob/dedup_mob_a
var/mob/dedup_mob_b
var/area/dedup_area_a
var/area/dedup_area_b
var/image/dedup_img_a
var/image/dedup_img_b
var/turf/dedup_turf_a1
var/turf/dedup_turf_a2
var/turf/dedup_turf_b
var/obj/dedup_cached_a/dedup_cached_inst_a
var/obj/dedup_cached_b/dedup_cached_inst_b
var/obj/dedup_ov_a
var/obj/dedup_ov_b
var/obj/dedup_nested_a
var/obj/dedup_nested_b
var/obj/dedup_held_a
var/obj/dedup_held_b
var/dedup_saved_appearance
var/obj/dedup_3way_obj
var/dedup_3way_survivor_id

/proc/appearance_id_of(thing)
	return "\ref[thing:appearance]"

/proc/make_dedup_fixtures()
	world.maxx = 4
	world.maxy = 4
	world.maxz = 1

	dedup_obj_a = new
	dedup_obj_a.name = "dedup_obj"
	dedup_obj_a.icon = 'crate.dmi'
	dedup_obj_a.mouse_over_pointer = 'crate.dmi'
	dedup_obj_a.mouse_drag_pointer = 'crate.dmi'
	dedup_obj_a.mouse_drop_pointer = 'crate.dmi'

	dedup_obj_b = new
	dedup_obj_b.name = "dedup_obj"
	dedup_obj_b.icon = 'lamp.dmi'
	dedup_obj_b.mouse_over_pointer = 'lamp.dmi'
	dedup_obj_b.mouse_drag_pointer = 'lamp.dmi'
	dedup_obj_b.mouse_drop_pointer = 'lamp.dmi'

	dedup_mob_a = new
	dedup_mob_a.name = "dedup_mob"
	dedup_mob_a.icon = 'crate.dmi'

	dedup_mob_b = new
	dedup_mob_b.name = "dedup_mob"
	dedup_mob_b.icon = 'lamp.dmi'

	dedup_area_a = new
	dedup_area_a.name = "dedup_area"
	dedup_area_a.icon = 'crate.dmi'

	dedup_area_b = new
	dedup_area_b.name = "dedup_area"
	dedup_area_b.icon = 'lamp.dmi'

	dedup_img_a = image('crate.dmi')
	dedup_img_b = image('lamp.dmi')

	dedup_turf_a1 = locate(1, 1, 1)
	dedup_turf_a1.name = "dedup_turf"
	dedup_turf_a1.icon = 'crate.dmi'

	dedup_turf_a2 = locate(1, 2, 1)
	dedup_turf_a2.name = "dedup_turf"
	dedup_turf_a2.icon = 'crate.dmi'

	dedup_turf_b = locate(2, 1, 1)
	dedup_turf_b.name = "dedup_turf"
	dedup_turf_b.icon = 'lamp.dmi'

	dedup_cached_inst_a = new /obj/dedup_cached_a
	dedup_cached_inst_b = new /obj/dedup_cached_b

	var/obj/dedup_cache_only_a/tmp_a = new
	var/obj/dedup_cache_only_b/tmp_b = new
	del(tmp_a)
	del(tmp_b)

	dedup_ov_a = new
	dedup_ov_a.name = "dedup_ov"
	dedup_ov_a.overlays += list(image('crate.dmi'), image('crate.dmi'))
	dedup_ov_a.underlays += list(image('crate.dmi'), image('crate.dmi'))

	dedup_ov_b = new
	dedup_ov_b.name = "dedup_ov"
	dedup_ov_b.overlays += list(image('lamp.dmi'), image('lamp.dmi'))
	dedup_ov_b.underlays += list(image('lamp.dmi'), image('lamp.dmi'))

	dedup_nested_a = new
	dedup_nested_a.name = "dedup_nested"
	var/image/mid_a = image(null)
	mid_a.overlays += image('crate.dmi')
	mid_a.underlays += image('crate.dmi')
	dedup_nested_a.overlays += mid_a

	dedup_nested_b = new
	dedup_nested_b.name = "dedup_nested"
	var/image/mid_b = image(null)
	mid_b.overlays += image('lamp.dmi')
	mid_b.underlays += image('lamp.dmi')
	dedup_nested_b.overlays += mid_b

	dedup_held_a = new
	dedup_held_a.name = "dedup_held"
	dedup_held_a.icon = 'crate.dmi'

	dedup_held_b = new
	dedup_held_b.name = "dedup_held"
	dedup_held_b.icon = 'lamp.dmi'

	dedup_saved_appearance = dedup_held_a.appearance
	return "made"

/proc/make_dedup_3way()
	var/turf/t_surv = locate(3, 1, 1)
	t_surv.name = "dedup_3way"
	t_surv.icon = 'lamp.dmi'
	t_surv.mouse_over_pointer = 'lamp.dmi'
	dedup_3way_survivor_id = appearance_id_of(t_surv)

	var/turf/t_dup1 = locate(3, 2, 1)
	t_dup1.name = "dedup_3way"
	t_dup1.icon = 'crate.dmi'
	t_dup1.mouse_over_pointer = 'lamp.dmi'

	dedup_3way_obj = new
	dedup_3way_obj.appearance = t_surv.appearance
	if(appearance_id_of(dedup_3way_obj) != dedup_3way_survivor_id)
		return "mismatch"
	dedup_3way_obj.mouse_over_pointer = 'crate.dmi'

	t_surv.icon = null
	t_surv.name = "dedup_3way_cleared"
	t_dup1.icon = null
	t_dup1.name = "dedup_3way_cleared"
	return "made"

/proc/reset_dedup_a_to_crate()
	dedup_obj_a.icon = 'crate.dmi'
	dedup_obj_a.mouse_over_pointer = 'crate.dmi'
	dedup_obj_a.mouse_drag_pointer = 'crate.dmi'
	dedup_obj_a.mouse_drop_pointer = 'crate.dmi'
	dedup_mob_a.icon = 'crate.dmi'
	dedup_area_a.icon = 'crate.dmi'
	dedup_img_a.icon = 'crate.dmi'
	dedup_turf_a1.icon = 'crate.dmi'
	dedup_turf_a2.icon = 'crate.dmi'
	dedup_ov_a.overlays = list(image('crate.dmi'), image('crate.dmi'))
	dedup_ov_a.underlays = list(image('crate.dmi'), image('crate.dmi'))
	var/image/mid_a = image(null)
	mid_a.overlays += image('crate.dmi')
	mid_a.underlays += image('crate.dmi')
	dedup_nested_a.overlays = list(mid_a)
	dedup_held_a.icon = 'crate.dmi'
	return "reset"

/proc/check_dedup_cache_only_equal()
	var/obj/dedup_cache_only_a/a = new
	var/obj/dedup_cache_only_b/b = new
	var/same = ("\ref[a.appearance]" == "\ref[b.appearance]")
	del(a)
	del(b)
	return same

/proc/check_dedup_cached_new_equal()
	var/obj/dedup_cached_a/a = new
	var/obj/dedup_cached_b/b = new
	var/same = ("\ref[a.appearance]" == "\ref[b.appearance]") && ("\ref[a.appearance]" == "\ref[dedup_cached_inst_b.appearance]")
	del(a)
	del(b)
	return same

/proc/churn_dedup_objects()
	var/list/created = list()
	for(var/i in 1 to 32)
		var/obj/item = new
		item.name = "churn [i]"
		item.icon = 'lamp.dmi'
		created += item
	for(var/obj/item in created)
		del(item)
	var/obj/check = new
	check.name = "dedup_obj"
	check.icon = 'lamp.dmi'
	check.mouse_over_pointer = 'lamp.dmi'
	check.mouse_drag_pointer = 'lamp.dmi'
	check.mouse_drop_pointer = 'lamp.dmi'
	var/same = ("\ref[check.appearance]" == "\ref[dedup_obj_a.appearance]")
	del(check)
	return same

var/last_calls = 0

/proc/last_in_file()
	return "last [++last_calls]"
