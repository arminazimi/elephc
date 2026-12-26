//! Purpose:
//! Regressions for by-reference arguments: a `global` variable passed from a function is the
//! global itself, and `var_dump()` marks a property only while its reference is shared.
//!
//! Called from:
//! - `cargo test --test codegen_tests_runtime` through the runtime GC module.
//!
//! Key details:
//! - Each callee reads the global directly during the call, so a copy would answer stale.
//! - Expected output was checked against PHP 8.3, with a clean heap.

use crate::support::*;

/// Runs `source` with heap debugging and asserts its output and a balanced heap.
fn assert_live(source: &str, expected: &str) {
    let out = compile_and_run_with_heap_debug(source);
    assert!(out.success, "program failed: {}", out.stderr);
    assert_eq!(out.stdout, expected);
    assert!(out.stderr.contains("HEAP DEBUG: leak summary: clean"), "{}", out.stderr);
}

/// A `global` variable passed from a function keeps the callee's writes and shows them at once.
#[test]
fn test_by_ref_global_argument_from_function_keeps_writes() {
    assert_live(r#"<?php
function push(array &$a) { global $g; $a[] = 2; echo count($g), ";"; }
function replace(array &$a) { global $g; $a = [9, 9]; echo implode(",", $g), ";"; }
class M {
    static function s(array &$a) { $a[] = 3; }
    public function m(array &$a) { $a[] = 4; }
    static function run() { global $g; self::s($g); (new M)->m($g); echo count($g), ";"; }
}
function run() { global $g; push($g); push($g); M::run(); replace($g); echo implode(",", $g); }
$g = [1];
run();
"#, "2;3;5;9,9;9,9");
}

/// A `global` holding an object is bound to a class-typed parameter, so a replacement is kept
/// and visible at once, and a global of another type is still refused.
#[test]
fn test_by_ref_global_object_argument_is_the_global_itself() {
    assert_live(r#"<?php
class Foo { public function __construct(public int $n = 1) {} }
function swap(Foo &$x) { $x->n = 7; $x = new Foo($x->n + 1); global $o; echo $o->n, ";"; }
function run() { global $o; $o = new Foo(); swap($o); echo $o->n, ";"; }
for ($i = 0; $i < 3; $i++) { run(); }
function typed(Foo &$x) { echo "in"; }
function refuse() { global $z; $z = 5; try { typed($z); } catch (TypeError $e) { echo "TypeError"; } }
refuse();
"#, "8;8;8;8;8;8;TypeError");
}

/// A property that was bound to a parameter and has no other alias dumps without `&`.
#[test]
fn test_var_dump_omits_reference_marker_after_by_ref_call() {
    assert_live(r#"<?php
class O { public array $items = [1]; public int $n = 1; }
function push(array &$a) { $a[] = 2; }
function num(int &$a) { $a = 3; }
$o = new O;
push($o->items);
num($o->n);
var_dump($o->items);
ob_start();
var_dump($o);
echo str_contains(ob_get_clean(), "&") ? "marked" : "plain", "\n";
$r = &$o->n;
ob_start();
var_dump($o);
echo str_contains(ob_get_clean(), "&int(3)") ? "marked" : "plain", "\n";
"#, "array(2) {\n  [0]=>\n  int(1)\n  [1]=>\n  int(2)\n}\nplain\nmarked\n");
}

/// A property or static property passed by reference is read live inside the callee.
#[test]
fn test_by_ref_property_argument_is_read_live_during_the_call() {
    assert_live(
        r#"<?php
class P {
    public array $items = [];
    public int $n = 1;
    public string $s = "a";
    public static array $list = [];
}
function add(array &$a, P $p) { $a[] = 'x'; echo count($p->items), ";"; $a = ['y']; echo $p->items[0], ";"; }
function bump(int &$n, P $p) { $n++; echo $p->n, ";"; }
function str(string &$s, P $p) { $s .= "b"; echo $p->s, ";"; }
function push(array &$a) { $a[] = 1; echo count(P::$list), ";"; }
$p = new P;
add($p->items, $p);
bump($p->n, $p);
str($p->s, $p);
push(P::$list);
"#,
        "1;y;2;ab;1;",
    );
}

/// A live write of a value the declared property refuses throws and keeps the property,
/// for instance properties, their clones and static properties.
#[test]
fn test_live_property_reference_keeps_the_declared_type() {
    // Unwinding out of the callee leaks its boxed argument, with or without a live binding,
    // so this case asserts output only.
    let out = compile_and_run(
        r#"<?php
class P { public int $n = 1; public static int $k = 0; }
function put(int &$x, mixed $v) { $x = $v; }
$p = new P;
$c = clone $p;
try { put($c->n, "zz"); } catch (TypeError $e) { echo $e->getMessage(), ";"; }
try { put(P::$k, "zz"); } catch (TypeError $e) { echo $e->getMessage(), ";"; }
put($p->n, "7");
echo $c->n, ";", P::$k, ";", $p->n;
"#,
    );
    assert_eq!(
        out,
        "Cannot assign string to reference held by property P::$n of type int;\
Cannot assign string to reference held by property P::$k of type int;1;0;7",
    );
}

/// Nullable properties are read live, and a live write still checks the declared class.
#[test]
fn test_nullable_property_argument_is_read_live_and_checked() {
    // Unwinding out of the callee leaks its boxed argument, so this case asserts output only.
    let out = compile_and_run(
        r#"<?php
class A {}
class P { public ?A $a = null; public ?int $n = 2; public ?array $l = null; public A $o; }
function fa(?A &$x, P $p) { $x = new A; echo get_class($p->a), ";"; }
function fn1(?int &$x, P $p) { $x = 9; echo $p->n, ";"; }
function fl(?array &$x, P $p) { $x = [1]; echo count($p->l), ";"; }
function put(?A &$x, mixed $v) { $x = $v; }
function obj(A &$x, mixed $v) { $x = $v; }
$p = new P;
$p->o = new A;
fa($p->a, $p);
fn1($p->n, $p);
fl($p->l, $p);
try { put($p->a, "zz"); } catch (TypeError $e) { echo $e->getMessage(), ";"; }
try { obj($p->o, 5); } catch (TypeError $e) { echo $e->getMessage(), ";"; }
"#,
    );
    assert_eq!(
        out,
        "A;9;1;Cannot assign string to reference held by property P::$a of type ?A;\
Cannot assign int to reference held by property P::$o of type A;",
    );
}

/// A union property is read live, and every write through it, from a statically typed value,
/// a `mixed` one or an escaped alias, is converted or refused as PHP does.
#[test]
fn test_live_union_property_reference_converts_like_php() {
    assert_live(r#"<?php
class Foo {} class Bar {}
function m(mixed $v) { return $v; }
class H {
    public int|string $v = 1;
    public Foo|Bar $o;
    public int|float $g = 1;
    public static int|string $s = 1;
}
function text(int|string &$x, H $h) { $x = "z"; echo $h->v, ";"; $x = m(2.0); echo gettype($h->v), ";"; }
function escape(int|string &$x, H $h) {
    try { widen($x); } catch (TypeError $e) { echo $e->getMessage(), ";"; }
    echo $h->v, ";";
}
function widen(mixed &$m) { $m = [1]; }
function shared(int|string &$x, mixed $s) { $x = $s; echo gettype(H::$s), ";"; }
function swap(Foo|Bar &$x, H $h) { $x = new Bar(); echo get_class($h->o), ";"; }
function number(int|float &$x, mixed $s, H $h) {
    try { $x = $s; } catch (TypeError $e) { echo "TypeError;"; }
    echo gettype($h->g), ";";
}
for ($i = 0; $i < 2; $i++) {
    $h = new H(); $h->o = new Foo();
    text($h->v, $h);
    escape($h->v, $h);
    shared(H::$s, 1.0); shared(H::$s, "q");
    swap($h->o, $h); echo get_class($h->o), ";";
    number($h->g, "1.5", $h); number($h->g, "x", $h);
    $c = clone $h; text($c->v, $c); echo $h->v, "|";
}
"#, &"z;integer;Cannot assign array to reference held by property H::$v of type string|int;2;\
integer;string;Bar;Bar;double;TypeError;double;z;integer;2|".repeat(2));
}

/// A non-nullable object property, instance or static, is bound to its class's by-reference
/// parameter, and still works on the calls that copy it.
#[test]
fn test_live_object_property_argument_is_replaced_in_place() {
    assert_live(r#"<?php
class A { public function __construct(public int $n = 1) {} }
class H {
    public A $a;
    public static A $s;
    public function __construct() { $this->a = new A(); }
}
function lv(A &$x, H $h) { $x = new A($x->n + 1); echo $h->a->n, ";"; $h->a = new A(50); echo $x->n, ";"; }
function st(A &$x) { $x = new A($x->n + 1); echo H::$s->n, ";"; }
function mx(mixed &$m) { $m = new A($m->n + 10); }
function nu(?A &$m) { $m = new A($m->n + 100); }
for ($i = 0; $i < 2; $i++) {
    $h = new H(); H::$s = new A();
    lv($h->a, $h); mx($h->a); nu($h->a); echo $h->a->n, ";", get_class($h->a), ";";
    st(H::$s); mx(H::$s); nu(H::$s); echo H::$s->n, "|";
}
"#, &"2;50;160;A;2;112|".repeat(2));
}

/// `static::$property` passed by reference still compiles when dynamic `eval()` is present.
#[test]
fn test_late_static_property_argument_compiles_beside_eval() {
    let out = compile_and_run(
        r#"<?php
class C {
    public static int $n = 1;
    public static function run(): void { bump(static::$n); echo static::$n; }
}
function bump(int &$n) { $n++; }
C::run();
$code = $argc > 0 ? 'echo ";ok";' : '';
eval($code);
"#,
    );
    assert_eq!(out, "2;ok");
}

/// A value of another type written through a by-reference scalar property is converted as PHP
/// converts it, or refused with PHP's `TypeError`, for plain and nullable declarations.
#[test]
fn test_live_property_reference_converts_written_values() {
    assert_live(
        r#"<?php
class O {}
class C {
    public ?float $f = 0.5; public ?string $s = "a"; public ?int $i = 0; public ?bool $b = false;
    public float $pf = 0.5; public string $ps = "a"; public int $pi = 0;
    public static ?int $si = 1; public static string $ss = "";
}
function f(?float &$x, mixed $v) { $x = $v; }
function s(?string &$x, mixed $v) { $x = $v; }
function i(?int &$x, mixed $v) { $x = $v; }
function b(?bool &$x, mixed $v) { $x = $v; }
function pf(float &$x, mixed $v) { $x = $v; }
function ps(string &$x, mixed $v) { $x = $v; }
function pi_(int &$x, mixed $v) { $x = $v; }
foreach ($argc > 0 ? [2, "5", 1.0, true, null] : [] as $v) {
    $c = new C();
    f($c->f, $v); s($c->s, $v); i($c->i, $v); b($c->b, $v); i(C::$si, $v);
    echo json_encode([$c->f === null ? null : is_float($c->f), $c->s, $c->i, $c->b, C::$si]), "\n";
    if ($v !== null) {
        pf($c->pf, $v); ps($c->ps, $v); pi_($c->pi, $v); ps(C::$ss, $v);
        echo json_encode([is_float($c->pf), $c->ps, $c->pi, C::$ss]), "\n";
    }
}
foreach ($argc > 0 ? ["abc", new O()] : [] as $v) {
    $c = new C();
    try { i($c->i, $v); } catch (TypeError $e) { echo $e->getMessage(), "\n"; }
    try { ps($c->ps, $v); } catch (TypeError $e) { echo $e->getMessage(), "\n"; }
    echo $c->i, $c->ps, "\n";
}
"#,
        concat!(
            "[true,\"2\",2,true,2]\n[true,\"2\",2,\"2\"]\n",
            "[true,\"5\",5,true,5]\n[true,\"5\",5,\"5\"]\n",
            "[true,\"1\",1,true,1]\n[true,\"1\",1,\"1\"]\n",
            "[true,\"1\",1,true,1]\n[true,\"1\",1,\"1\"]\n",
            "[null,null,null,null,null]\n",
            "Cannot assign string to reference held by property C::$i of type ?int\n0abc\n",
            "Cannot assign O to reference held by property C::$i of type ?int\n",
            "Cannot assign O to reference held by property C::$ps of type string\n0a\n",
        ),
    );
}

/// Under `strict_types`, a write through a by-reference property accepts only the declared types
/// and `int` for `float`, throwing PHP's `TypeError` for everything else.
#[test]
fn test_live_property_reference_honors_strict_types() {
    assert_live(
        r#"<?php
declare(strict_types=1);
class C { public ?float $f = 0.5; public int $i = 0; public int|string $u = 0; }
function f(?float &$x, mixed $v) { $x = $v; }
function i(int &$x, mixed $v) { $x = $v; }
function u(int|string &$x, mixed $v) { $x = $v; }
foreach ($argc > 0 ? [2, "5", true] : [] as $v) {
    $c = new C();
    try { f($c->f, $v); } catch (TypeError $e) { echo $e->getMessage(), "\n"; }
    try { i($c->i, $v); } catch (TypeError $e) { echo $e->getMessage(), "\n"; }
    try { u($c->u, $v); } catch (TypeError $e) { echo $e->getMessage(), "\n"; }
    var_dump($c->f, $c->i, $c->u);
}
"#,
        concat!(
            "float(2)\nint(2)\nint(2)\n",
            "Cannot assign string to reference held by property C::$f of type ?float\n",
            "Cannot assign string to reference held by property C::$i of type int\n",
            "float(0.5)\nint(0)\nstring(1) \"5\"\n",
            "Cannot assign true to reference held by property C::$f of type ?float\n",
            "Cannot assign true to reference held by property C::$i of type int\n",
            "Cannot assign true to reference held by property C::$u of type string|int\n",
            "float(0.5)\nint(0)\nint(0)\n",
        ),
    );
}
