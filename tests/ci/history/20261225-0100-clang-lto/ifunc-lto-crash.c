typedef int (*fn)(int);
int impl_avx2(int x) __attribute__((target("avx2")));
int impl_avx2(int x) { return x + 2; }
static int impl_base(int x) { return x + 1; }
int f(int x) __attribute__((ifunc("resolve_f")));
__attribute__((unused)) static fn resolve_f(void) { __builtin_cpu_init(); return __builtin_cpu_supports("avx2") ? impl_avx2 : impl_base; }
struct vt { fn to; };
const struct vt table = { f };
int g(int x) { return f(x); }
