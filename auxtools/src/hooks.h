#pragma once

#ifdef _WIN32
#define LINUX_REGPARM2
#define LINUX_REGPARM3
#else
#define LINUX_REGPARM2 __attribute__((regparm(2)))
#define LINUX_REGPARM3 __attribute__((regparm(3)))
#endif

#ifdef __MINGW32__
#define USE_SJLJ
#endif

#ifdef USE_SJLJ
#include <setjmp.h>
#endif

#include <stdint.h>
#include <string>

#ifdef USE_SJLJ
extern jmp_buf* current_jmp;
#endif

struct Value {
	uint32_t type;
	uint32_t value;
};

static inline void clean(Value& val) {
    val.type &= 0xFF;
}

struct AuxtoolsException {
    AuxtoolsException(const char* pMessage)
        : message(pMessage)
    {}

    std::string message;
};

extern "C" bool runtime_intercepted;
extern "C" bool runtime_detour_enabled;

struct RuntimeContext {
    bool outer;

    RuntimeContext(bool intercept_exceptions)
        : outer(runtime_intercepted)
    {
        runtime_intercepted = intercept_exceptions;
    }

    ~RuntimeContext() {
        runtime_intercepted = outer;
    }
    RuntimeContext(const RuntimeContext&) = delete;
    RuntimeContext(RuntimeContext&&) = delete;
    RuntimeContext& operator=(const RuntimeContext&) = delete;
    RuntimeContext& operator=(RuntimeContext&&) = delete;
};

#define INTERCEPT_RUNTIMES          \
    if (!runtime_detour_enabled)    \
        return 0;                   \
    RuntimeContext ctx(true)

#ifdef __MINGW32__

struct RestoreJmpBuf
{
	jmp_buf *to_restore;

	RestoreJmpBuf() : to_restore(current_jmp) {}
	~RestoreJmpBuf() { current_jmp = to_restore; }
	RestoreJmpBuf(const RestoreJmpBuf &) = delete;
	RestoreJmpBuf(RestoreJmpBuf &&) = delete;
	RestoreJmpBuf &operator=(const RestoreJmpBuf &) = delete;
	RestoreJmpBuf &operator=(RestoreJmpBuf &&) = delete;
};

#define BYOND_TRY              \
	RestoreJmpBuf restore;     \
	jmp_buf jmp;               \
	current_jmp = &jmp;        \
	int jmp_val = setjmp(jmp); \
	if (jmp_val == 0)
#define BYOND_CATCH \
	else

#else

#define BYOND_TRY try
#define BYOND_CATCH catch (AuxtoolsException _)

#endif
