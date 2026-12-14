#include "hooks.h"
#include "raw_types/funcs.h"

extern "C" uint8_t auxtest_header_string_id(uint32_t *out, const char *text)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		*out = get_string_id_byond(text, 2, 0, 1);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}

extern "C" uint8_t auxtest_header_call(Value *out, Value usr, Value src, uint32_t name)
{
	INTERCEPT_RUNTIMES;

	BYOND_TRY
	{
		clean(usr);
		clean(src);
		*out = call_datum_proc_by_name_byond(usr, 2, name, src, nullptr, 0, 0, 0);
		return 1;
	}
	BYOND_CATCH
	{
		return 0;
	}
}
