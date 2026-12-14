#pragma once

#include "../hooks.h"

#define DECLARE_byond(name, ret_type, params)    \
	using Fn##name##_byond = ret_type(*) params; \
	extern "C" Fn##name##_byond name##_byond;

#define DECLARE_byond_REGPARM2(name, ret_type, params)          \
	using Fn##name##_byond = ret_type(LINUX_REGPARM2 *) params; \
	extern "C" Fn##name##_byond name##_byond;

#define DECLARE_byond_REGPARM3(name, ret_type, params)          \
	using Fn##name##_byond = ret_type(LINUX_REGPARM3 *) params; \
	extern "C" Fn##name##_byond name##_byond;

DECLARE_byond(call_proc_by_id, Value, (Value, uint32_t, uint32_t, uint32_t, Value, const Value *, uint32_t, uint32_t, uint32_t));
DECLARE_byond(call_datum_proc_by_name, Value, (Value, uint32_t, uint32_t, Value, const Value *, uint32_t, uint32_t, uint32_t));
DECLARE_byond(get_proc_array_entry, void *, (uint32_t));
DECLARE_byond_REGPARM3(get_string_id, uint32_t, (const char *, uint8_t, uint8_t, uint8_t));
DECLARE_byond(get_variable, Value, (Value, uint32_t));
DECLARE_byond(read_pointer, bool, (const Value *, Value *));
DECLARE_byond(set_variable, void, (Value, uint32_t, Value));
DECLARE_byond(get_string_table_entry, void *, (uint32_t));
DECLARE_byond(inc_ref_count, void, (Value));
DECLARE_byond(dec_ref_count, void, (Value));
DECLARE_byond(get_assoc_element, Value, (Value, Value));
DECLARE_byond(set_assoc_element, void, (Value, Value, Value));
DECLARE_byond(create_list, uint32_t, (uint32_t));
DECLARE_byond_REGPARM2(append_to_list, void, (Value, Value));
DECLARE_byond(value_is_list, bool, (Value, uint8_t pointer_to_list_is_list));
DECLARE_byond(get_misc_by_id, void *, (uint32_t));
DECLARE_byond(to_string, uint32_t, (Value));

#undef DECLARE_byond
#undef DECLARE_byond_REGPARM2
#undef DECLARE_byond_REGPARM3
