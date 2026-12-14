#include "funcs.h"

#ifdef USE_SJLJ
jmp_buf *current_jmp;
#endif

extern "C"
{
	Fncall_proc_by_id_byond call_proc_by_id_byond = nullptr;
	Fncall_datum_proc_by_name_byond call_datum_proc_by_name_byond = nullptr;
	Fnget_proc_array_entry_byond get_proc_array_entry_byond = nullptr;
	Fnget_string_id_byond get_string_id_byond = nullptr;
	Fnget_variable_byond get_variable_byond = nullptr;
	Fnread_pointer_byond read_pointer_byond = nullptr;
	Fnset_variable_byond set_variable_byond = nullptr;
	Fnget_string_table_entry_byond get_string_table_entry_byond = nullptr;
	Fninc_ref_count_byond inc_ref_count_byond = nullptr;
	Fndec_ref_count_byond dec_ref_count_byond = nullptr;
	Fnget_assoc_element_byond get_assoc_element_byond = nullptr;
	Fnset_assoc_element_byond set_assoc_element_byond = nullptr;
	Fncreate_list_byond create_list_byond = nullptr;
	Fnappend_to_list_byond append_to_list_byond = nullptr;
	Fnvalue_is_list_byond value_is_list_byond = nullptr;
	Fnget_misc_by_id_byond get_misc_by_id_byond = nullptr;
	Fnto_string_byond to_string_byond = nullptr;

	using Fnremove_from_list_byond = bool (*)(Value, Value);
	Fnremove_from_list_byond remove_from_list_byond = nullptr;
	using Fnremove_from_list_regparm_byond = bool(LINUX_REGPARM2 *)(Value, Value);
	bool remove_from_list_in_registers = false;
	using Fnget_length_count_byond = uint32_t (*)(Value);
	bool get_length_returns_count = false;
#ifdef _WIN32
	using Fnget_length_byond = uint32_t (*)(Value);
#else
	using Fnget_length_byond = Value (*)(Value);
#endif
	Fnget_length_byond get_length_byond = nullptr;
}

static constexpr uint8_t VALUE_TAG_NUMBER = 0x2A;
static constexpr uint8_t STRING_ENCODING_UTF8 = 2;
static constexpr uint8_t POINTER_TO_LIST_IS_NOT_LIST = 0;

#ifndef _WIN32
static uint32_t length_value_to_count(Value length)
{
	if ((length.type & 0xFF) != VALUE_TAG_NUMBER)
	{
		return 0;
	}
	float count;
	__builtin_memcpy(&count, &length.value, sizeof(count));
	if (!(count > 0.0f))
	{
		return 0;
	}
	return static_cast<uint32_t>(count);
}
#endif

extern "C" uint8_t call_proc_by_id(
	Value *out,
	Value usr,
	uint32_t proc_type,
	uint32_t proc_id,
	uint32_t override_depth,
	Value src,
	const Value *args,
	uint32_t args_count,
	uint32_t callback,
	uint32_t callback_value)
{
	if (!runtime_detour_enabled)
		return 0;
	RuntimeContext ctx(false);

	BYOND_TRY
	{
		*out = call_proc_by_id_byond(usr, proc_type, proc_id, override_depth, src, args, args_count, callback, callback_value);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t call_datum_proc_by_name(
	Value *out,
	Value usr,
	uint32_t proc_type,
	uint32_t proc_name,
	Value src,
	Value *args,
	uint32_t args_count,
	uint32_t callback,
	uint32_t callback_value)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		clean(usr);
		clean(src);
		for (uint32_t i = 0; i < args_count; i++)
		{
			clean(args[i]);
		}
		*out = call_datum_proc_by_name_byond(usr, proc_type, proc_name, src, args, args_count, callback, callback_value);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t get_proc_array_entry(void **out, uint32_t id)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		*out = get_proc_array_entry_byond(id);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t get_string_id(uint32_t *out, const char *data)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		*out = get_string_id_byond(data, STRING_ENCODING_UTF8, 0, 1);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t get_variable(Value *out, Value datum, uint32_t string_id)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		clean(datum);
		*out = get_variable_byond(datum, string_id);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t read_pointer(Value *out, const Value *pointer)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		return read_pointer_byond(pointer, out) ? 1 : 0;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t set_variable(Value datum, uint32_t string_id, Value value)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		clean(datum);
		clean(value);
		set_variable_byond(datum, string_id, value);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t get_string_table_entry(void **out, uint32_t string_id)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		*out = get_string_table_entry_byond(string_id);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t inc_ref_count(Value value)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		clean(value);
		inc_ref_count_byond(value);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t dec_ref_count(Value value)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		clean(value);
		dec_ref_count_byond(value);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t get_assoc_element(Value *out, Value datum, Value index)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		clean(datum);
		clean(index);
		*out = get_assoc_element_byond(datum, index);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t set_assoc_element(Value datum, Value index, Value value)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		clean(datum);
		clean(index);
		clean(value);
		set_assoc_element_byond(datum, index, value);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t create_list(uint32_t *out, uint32_t reserve_capacity)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		*out = create_list_byond(reserve_capacity);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t append_to_list(Value list, Value value)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		clean(list);
		clean(value);
		append_to_list_byond(list, value);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t remove_from_list(Value list, Value value)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		clean(list);
		clean(value);
		if (remove_from_list_in_registers)
		{
			reinterpret_cast<Fnremove_from_list_regparm_byond>(remove_from_list_byond)(list, value);
		}
		else
		{
			remove_from_list_byond(list, value);
		}
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t get_length(uint32_t *out, Value value)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		clean(value);
#ifdef _WIN32
		*out = get_length_byond(value);
#else
		if (get_length_returns_count)
		{
			*out = reinterpret_cast<Fnget_length_count_byond>(reinterpret_cast<void *>(get_length_byond))(value);
		}
		else
		{
			*out = length_value_to_count(get_length_byond(value));
		}
#endif
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t value_is_list(uint8_t *out, Value value)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		clean(value);
		*out = value_is_list_byond(value, POINTER_TO_LIST_IS_NOT_LIST);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t get_misc_by_id(void **out, uint32_t index)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		*out = get_misc_by_id_byond(index);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t to_string(uint32_t *out, Value value)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		clean(value);
		*out = to_string_byond(value);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}
