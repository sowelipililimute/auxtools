#include "raw_types/funcs.h"

#include <chrono>
#if defined(_MSC_VER)
#include <intrin.h>
#else
#include <x86intrin.h>
#endif

using Runtime_Ptr = void(*)(char *pError);
using CallProc_Callback = void(*)(Value, uint32_t);
using CallProcById_Ptr = Value(*)(Value, uint32_t, uint32_t, uint32_t, Value, Value*, uint32_t, CallProc_Callback, uint32_t);

using CallProcById_Hook_Ptr = Value(*)(Value, uint32_t, uint32_t, uint32_t, Value, Value*, uint32_t, uint32_t, uint32_t);

static const uint32_t PROC_TYPE_DISCARD_RESULT = 0x04;

extern "C" {
	Runtime_Ptr runtime_byond = nullptr;

	Runtime_Ptr runtime_original = nullptr;
	CallProcById_Ptr call_proc_by_id_original = nullptr;
}

extern "C" {
	bool runtime_intercepted = false;
	bool runtime_detour_enabled = false;
}

#if defined(__i386__) && !defined(_WIN32)
extern "C" void call_keeping_registers(void* function, const uint32_t* words);
__asm__(
	".text\n"
	".globl call_keeping_registers\n"
	".hidden call_keeping_registers\n"
	".type call_keeping_registers, @function\n"
	"call_keeping_registers:\n"
	"	.cfi_startproc\n"
	"	pushl %ebp\n"
	"	.cfi_adjust_cfa_offset 4\n"
	"	.cfi_rel_offset ebp, 0\n"
	"	pushl %ebx\n"
	"	.cfi_adjust_cfa_offset 4\n"
	"	.cfi_rel_offset ebx, 0\n"
	"	pushl %esi\n"
	"	.cfi_adjust_cfa_offset 4\n"
	"	.cfi_rel_offset esi, 0\n"
	"	pushl %edi\n"
	"	.cfi_adjust_cfa_offset 4\n"
	"	.cfi_rel_offset edi, 0\n"
	"	movl 20(%esp), %eax\n"
	"	movl 24(%esp), %edx\n"
	"	subl $12, %esp\n"
	"	.cfi_adjust_cfa_offset 12\n"
	"	pushl 44(%edx)\n"
	"	pushl 40(%edx)\n"
	"	pushl 36(%edx)\n"
	"	pushl 32(%edx)\n"
	"	pushl 28(%edx)\n"
	"	pushl 24(%edx)\n"
	"	pushl 20(%edx)\n"
	"	pushl 16(%edx)\n"
	"	pushl 12(%edx)\n"
	"	pushl 8(%edx)\n"
	"	pushl 4(%edx)\n"
	"	pushl (%edx)\n"
	"	.cfi_adjust_cfa_offset 48\n"
	"	call *%eax\n"
	"	.cfi_adjust_cfa_offset -4\n"
	"	addl $56, %esp\n"
	"	.cfi_adjust_cfa_offset -56\n"
	"	popl %edi\n"
	"	.cfi_adjust_cfa_offset -4\n"
	"	.cfi_restore edi\n"
	"	popl %esi\n"
	"	.cfi_adjust_cfa_offset -4\n"
	"	.cfi_restore esi\n"
	"	popl %ebx\n"
	"	.cfi_adjust_cfa_offset -4\n"
	"	.cfi_restore ebx\n"
	"	popl %ebp\n"
	"	.cfi_adjust_cfa_offset -4\n"
	"	.cfi_restore ebp\n"
	"	ret\n"
	"	.cfi_endproc\n"
	".size call_keeping_registers, .-call_keeping_registers\n"
);
#endif

static Value call_original(
	Value usr,
	uint32_t proc_type,
	uint32_t proc_id,
	uint32_t override_depth,
	Value src,
	Value* args,
	uint32_t args_count,
	CallProc_Callback callback,
	uint32_t callback_value
) {
#if defined(__i386__) && !defined(_WIN32)
	Value ret;
	const uint32_t words[12] = {
		(uint32_t)&ret, usr.type, usr.value, proc_type, proc_id, override_depth,
		src.type, src.value, (uint32_t)args, args_count, (uint32_t)callback, callback_value
	};
	call_keeping_registers((void*)call_proc_by_id_original, words);
	return ret;
#else
	return call_proc_by_id_original(usr, proc_type, proc_id, override_depth, src, args, args_count, callback, callback_value);
#endif
}

extern "C" void on_runtime(const char* pError);

extern "C" void runtime_hook(char* pError) {
	const char* pErrorCorrected = (pError != nullptr) ? pError : "<null>";
	if (runtime_intercepted) {
#ifdef USE_SJLJ
		longjmp(*current_jmp, 1);
#else
		throw AuxtoolsException(pErrorCorrected);
#endif
		return;
	}

	on_runtime(pErrorCorrected);
	return runtime_original(pError);
}

extern "C" uint8_t call_proc_by_id_hook(
	Value* ret,
	Value usr,
	uint32_t proc_type,
	uint32_t proc_id,
	uint32_t override_depth,
	Value src,
	Value* args,
	uint32_t args_count,
	CallProc_Callback callback,
	uint32_t callback_value);

static const uint8_t HOOK_DECLINED = 0;
static const uint8_t HOOK_HANDLED = 1;
static const uint32_t NO_CALLING_PROC = 0xFFFFFFFF;

using ProfileBegin_Ptr = uint64_t(*)(uint32_t);
using ProfileEnd_Ptr = void(*)(uint32_t, bool, uint64_t, uint64_t, uint64_t);
using CallerReaderEnter_Ptr = uint32_t(*)();
using CallerReaderLeave_Ptr = void(*)(uint32_t);

extern "C" {
	ProfileBegin_Ptr call_proc_by_id_profile_begin = nullptr;
	ProfileEnd_Ptr call_proc_by_id_profile_end = nullptr;
	uint8_t call_proc_by_id_profile_tsc = 0;
	uint64_t call_proc_by_id_profile_excluded = 0;
	uint64_t call_proc_by_id_profile_children = 0;
	uint64_t call_proc_by_id_profile_clamps = 0;
	uint64_t call_proc_by_id_profile_self_clamps = 0;

	uint32_t call_proc_by_id_calling_proc = NO_CALLING_PROC;
	const uint32_t* call_proc_by_id_pending_nested = nullptr;

	const uint8_t* call_proc_by_id_caller_readers = nullptr;
	uint32_t call_proc_by_id_caller_reader_count = 0;
	CallerReaderEnter_Ptr call_proc_by_id_caller_reader_enter = nullptr;
	CallerReaderLeave_Ptr call_proc_by_id_caller_reader_leave = nullptr;
}

extern "C" void call_proc_by_id_sleep_rose(uint32_t caller);
extern "C" void call_proc_by_id_sleep_rose_unnamed();

static inline uint64_t profile_now() {
	if (call_proc_by_id_profile_tsc) {
		return __rdtsc();
	}
	return static_cast<uint64_t>(
		std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now().time_since_epoch()).count()
	);
}

extern "C" uint64_t call_proc_by_id_profile_now() {
	return profile_now();
}

struct ProfileSample {
	ProfileEnd_Ptr end;
	uint64_t token;
	uint64_t start;
	uint64_t excluded_start;
	uint64_t children_start;

	explicit ProfileSample(uint32_t proc_id) : end(call_proc_by_id_profile_end), token(0), start(0), excluded_start(0), children_start(0) {
		if (end == nullptr) {
			return;
		}
		uint64_t begin_at = profile_now();
		token = call_proc_by_id_profile_begin(proc_id);
		start = profile_now();
		call_proc_by_id_profile_excluded += start - begin_at;
		restamp_baselines();
	}

	void restamp_baselines() {
		excluded_start = call_proc_by_id_profile_excluded;
		children_start = call_proc_by_id_profile_children;
	}

	void restamp() {
		if (end == nullptr) {
			return;
		}
		restamp_baselines();
		start = profile_now();
	}

	void close(uint32_t proc_id, bool hooked) {
		if (end == nullptr || end != call_proc_by_id_profile_end) {
			return;
		}
		uint64_t inclusive = 0;
		uint64_t self_time = 0;
		uint64_t wall = profile_now() - start;
		uint64_t excluded = call_proc_by_id_profile_excluded - excluded_start;
		if (excluded > wall) {
			++call_proc_by_id_profile_clamps;
		} else {
			inclusive = wall - excluded;
		}
		uint64_t children = call_proc_by_id_profile_children - children_start;
		if (children > inclusive) {
			++call_proc_by_id_profile_self_clamps;
		} else {
			self_time = inclusive - children;
		}
		call_proc_by_id_profile_children = children_start + inclusive;
		uint64_t end_at = profile_now();
		end(proc_id, hooked, token, inclusive, self_time);
		call_proc_by_id_profile_excluded += profile_now() - end_at;
	}
};

struct CallingProcScope {
	uint32_t enclosing;

	explicit CallingProcScope(uint32_t proc_id) : enclosing(call_proc_by_id_calling_proc) {
		call_proc_by_id_calling_proc = proc_id;
	}

	~CallingProcScope() {
		call_proc_by_id_calling_proc = enclosing;
	}

	CallingProcScope(const CallingProcScope&) = delete;
	CallingProcScope(CallingProcScope&&) = delete;
	CallingProcScope& operator=(const CallingProcScope&) = delete;
	CallingProcScope& operator=(CallingProcScope&&) = delete;
};

struct SleepWatchSample {
	const uint32_t* counter;
	uint32_t before;

	SleepWatchSample() : counter(call_proc_by_id_pending_nested), before(counter == nullptr ? 0 : *counter) {}

	void check(uint32_t enclosing) const {
		if (counter == nullptr || counter != call_proc_by_id_pending_nested || *counter <= before) {
			return;
		}
		if (enclosing == NO_CALLING_PROC) {
			call_proc_by_id_sleep_rose_unnamed();
			return;
		}
		call_proc_by_id_sleep_rose(enclosing);
	}
};

extern "C" uint8_t call_proc_by_id_current_caller(uint32_t* out) {
	if (call_proc_by_id_calling_proc == NO_CALLING_PROC) {
		return 0;
	}
	*out = call_proc_by_id_calling_proc;
	return 1;
}

struct CallerReaderScope {
	CallerReaderLeave_Ptr leave;
	uint32_t built;

	explicit CallerReaderScope(uint32_t proc_id) : leave(nullptr), built(0) {
		if (proc_id >= call_proc_by_id_caller_reader_count || !((call_proc_by_id_caller_readers[proc_id >> 3] >> (proc_id & 7)) & 1)) {
			return;
		}
		leave = call_proc_by_id_caller_reader_leave;
		built = call_proc_by_id_caller_reader_enter();
	}

	~CallerReaderScope() {
		if (built != 0) {
			leave(built);
		}
	}

	CallerReaderScope(const CallerReaderScope&) = delete;
	CallerReaderScope(CallerReaderScope&&) = delete;
	CallerReaderScope& operator=(const CallerReaderScope&) = delete;
	CallerReaderScope& operator=(CallerReaderScope&&) = delete;
};

extern "C" Value call_proc_by_id_hook_trampoline(
	Value usr,
	uint32_t proc_type,
	uint32_t proc_id,
	uint32_t override_depth,
	Value src,
	Value* args,
	uint32_t args_count,
	CallProc_Callback callback,
	uint32_t callback_value
) {
	Value ret;

	RuntimeContext runtime_scope(false);

	ProfileSample sample(proc_id);
	CallingProcScope calling(proc_id);
	SleepWatchSample pending;
	CallerReaderScope reader(proc_id);

	uint8_t outcome = call_proc_by_id_hook(&ret, usr, proc_type, proc_id, override_depth, src, args, args_count, callback, callback_value);
	if (outcome == HOOK_HANDLED) {
		clean(ret);
		if (callback != nullptr) {
			callback(ret, callback_value);
		}
		if (callback != nullptr || (proc_type & PROC_TYPE_DISCARD_RESULT)) {
			dec_ref_count_byond(ret);
			ret = Value{0, 0};
		}
	} else {
		if (outcome == HOOK_DECLINED) {
			sample.restamp();
		}
		ret = call_original(usr, proc_type, proc_id, override_depth, src, args, args_count, callback, callback_value);
	}
	sample.close(proc_id, outcome != HOOK_DECLINED);
	pending.check(calling.enclosing);
	return ret;
}

#ifndef _WIN32
struct ParentCallFrame {
	uint32_t proc_id;
	uint8_t flags;
	uint8_t override_depth;
	uint16_t unused;
	Value usr;
	Value src;
};

struct ParentCallEntry {
	uint32_t path;
	uint32_t name;
	uint32_t unused[8];
	uint32_t next_override;
};

using CallParentHandler_Ptr = Value(LINUX_REGPARM3 *)(const ParentCallFrame*, uint32_t, Value*, uint32_t);
using ResolveProcByName_Ptr = uint32_t(LINUX_REGPARM3 *)(uint32_t, uint32_t, uint32_t, Value, uint8_t*, uint32_t);

static const uint32_t NO_PARENT = 0xFFFF;
static const uint32_t PROC_TYPE_BY_NAME = 0x01;
static const uint32_t PARENT_PROC_TYPE_MASK = 0xEB;

extern "C" {
	CallParentHandler_Ptr call_parent_handler_byond = nullptr;
	ResolveProcByName_Ptr resolve_proc_by_name_byond = nullptr;
	CallParentHandler_Ptr call_parent_handler_original = nullptr;
}

extern "C" Value LINUX_REGPARM3 call_parent_handler_hook(const ParentCallFrame* frame, uint32_t proc_type, Value* args, uint32_t args_count) {
	const ParentCallEntry* entry = static_cast<const ParentCallEntry*>(get_proc_array_entry_byond(frame->proc_id));
	uint32_t depth = static_cast<uint8_t>(frame->override_depth + 1);
	uint32_t parent;
	if (proc_type & PROC_TYPE_BY_NAME) {
		uint8_t cannot_execute = 0;
		parent = resolve_proc_by_name_byond(proc_type & 0xFF, entry->name, depth, frame->src, &cannot_execute, 1);
	} else {
		parent = entry->next_override;
	}
	if (parent == NO_PARENT) {
		return call_parent_handler_original(frame, proc_type, args, args_count);
	}
	return call_proc_by_id_byond(frame->usr, proc_type & PARENT_PROC_TYPE_MASK, parent, depth, frame->src, args, args_count, 0, 0);
}
#endif
