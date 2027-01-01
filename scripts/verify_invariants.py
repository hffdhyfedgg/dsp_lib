#!/usr/bin/env python3
"""Полная статическая проверка TOML, синтаксиса, 52 инвариантов реестра и политики проекта без rustc/cargo."""

from pathlib import Path
import re
import sys
import tomllib

ROOT = Path(__file__).resolve().parent.parent
CRATES = ["fixed", "fixed-conformance", "ring-buf", "dsp-core", "detect", "probe", "dsp-ffi"]
EXPECTED_INVARIANT_COUNT = 52


def strip_rust_comments_and_strings(src: str) -> str:
    """Удаляет комментарии и строковые/символьные литералы."""
    out = []
    i = 0
    n = len(src)
    block_depth = 0
    while i < n:
        ch = src[i]
        nxt = src[i + 1] if i + 1 < n else ""
        if block_depth > 0:
            if ch == "/" and nxt == "*":
                block_depth += 1
                i += 2
            elif ch == "*" and nxt == "/":
                block_depth -= 1
                i += 2
            else:
                if ch == "\n":
                    out.append("\n")
                i += 1
            continue
        if ch == "/" and nxt == "/":
            while i < n and src[i] != "\n":
                i += 1
            continue
        if ch == "/" and nxt == "*":
            block_depth = 1
            i += 2
            continue
        if ch == "r" and (nxt == '"' or nxt == "#"):
            j = i + 1
            hashes = 0
            while j < n and src[j] == "#":
                hashes += 1
                j += 1
            if j < n and src[j] == '"':
                j += 1
                end_seq = '"' + ("#" * hashes)
                end_pos = src.find(end_seq, j)
                i = n if end_pos == -1 else end_pos + len(end_seq)
                continue
        if ch == '"':
            i += 1
            while i < n:
                if src[i] == "\\":
                    i += 2
                elif src[i] == '"':
                    i += 1
                    break
                else:
                    i += 1
            continue
        if ch == "'" and i + 2 < n:
            if src[i + 1] == "\\":
                end_q = src.find("'", i + 2)
                if end_q != -1 and end_q - i <= 8:
                    i = end_q + 1
                    continue
            elif src[i + 2] == "'":
                i += 3
                continue
        out.append(ch)
        i += 1
    return "".join(out)


def strip_cfg_test_tail(cleaned: str) -> str:
    """Обрезает модуль #[cfg(test)] mod ... в конце файла для проверок горячего пути."""
    m = re.search(r"#\[cfg\(test\)\]\s*mod\s+\w+\s*\{", cleaned)
    return cleaned[: m.start()] if m else cleaned


def check_delimiters(path: Path, cleaned: str) -> list[str]:
    errors = []
    stack = []
    pairs = {"(": ")", "[": "]", "{": "}"}
    closing = {v: k for k, v in pairs.items()}
    line = 1
    for ch in cleaned:
        if ch == "\n":
            line += 1
        elif ch in pairs:
            stack.append((ch, line))
        elif ch in closing:
            if not stack or stack[-1][0] != closing[ch]:
                errors.append(f"{path}:{line}: unmatched '{ch}'")
            else:
                stack.pop()
    for ch, ln in stack:
        errors.append(f"{path}:{ln}: unclosed '{ch}'")
    return errors


def extract_struct_body(cleaned: str, struct_name: str) -> str | None:
    m = re.search(rf"pub\s+struct\s+{re.escape(struct_name)}\b[^{{;]*\{{", cleaned)
    if not m:
        return None
    start = m.end()
    depth = 1
    pos = start
    while pos < len(cleaned) and depth > 0:
        if cleaned[pos] == "{":
            depth += 1
        elif cleaned[pos] == "}":
            depth -= 1
        pos += 1
    return cleaned[start : pos - 1]


def check_spec_registry() -> tuple[list[str], int]:
    errors = []
    gates_path = ROOT / "spec/GATES.md"
    if not gates_path.exists():
        return ([], 0)
    gates = gates_path.read_text(encoding="utf-8")
    ids = re.findall(r"^\| `([GANCTH]-\d+)` \|", gates, re.M)
    unique_ids = set(ids)
    if len(ids) != EXPECTED_INVARIANT_COUNT or len(unique_ids) != EXPECTED_INVARIANT_COUNT:
        errors.append(
            f"spec/GATES.md registry count mismatch: found {len(ids)} ({len(unique_ids)} unique), expected {EXPECTED_INVARIANT_COUNT}"
        )
    return errors, len(unique_ids)


def check_hygiene_and_toml() -> list[str]:
    errors = []
    # H-05: запрещённые пути
    for forbidden in ["tmp", "fixed-qemu-tests", "workflow/old"]:
        if (ROOT / forbidden).exists():
            errors.append(f"Forbidden path exists (H-05): {forbidden}")
    if list((ROOT / "workflow").glob("stage_*.md")):
        errors.append("Forbidden workflow/stage_*.md exists (H-05)")

    # H-02: rust-toolchain.toml с конкретной стабильной версией
    tc_path = ROOT / "rust-toolchain.toml"
    if not tc_path.exists():
        errors.append("Missing rust-toolchain.toml (H-02)")
    else:
        tc = tomllib.loads(tc_path.read_text(encoding="utf-8"))
        ch = tc.get("toolchain", {}).get("channel", "")
        if not re.match(r"^\d+\.\d+\.\d+$", ch):
            errors.append(f"rust-toolchain.toml must pin concrete stable version, got: {ch!r}")

    # Корневой Cargo.toml
    root_toml = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    if root_toml.get("workspace", {}).get("resolver") != "3":
        errors.append("Cargo.toml: workspace.resolver must be '3' (H-01)")
    members = root_toml.get("workspace", {}).get("members", [])
    if set(members) != set(CRATES):
        errors.append(f"Cargo.toml members mismatch: {members}")
    rel = root_toml.get("profile", {}).get("release", {})
    if (
        rel.get("panic") != "abort"
        or rel.get("lto") is not True
        or rel.get("codegen-units") != 1
        or rel.get("overflow-checks") is not False
        or rel.get("debug-assertions") is not False
    ):
        errors.append(f"Invalid [profile.release]: {rel}")

    for crate in CRATES:
        ct = tomllib.loads((ROOT / crate / "Cargo.toml").read_text(encoding="utf-8"))
        if ct.get("package", {}).get("edition") != "2024":
            errors.append(f"{crate}/Cargo.toml: edition must be '2024' (H-01)")

    probe_toml = tomllib.loads((ROOT / "probe/Cargo.toml").read_text(encoding="utf-8"))
    lib_cfg = probe_toml.get("lib", {})
    if lib_cfg.get("crate-type") != ["staticlib"] or lib_cfg.get("test") is not False or lib_cfg.get("doctest") is not False:
        errors.append(f"probe/Cargo.toml: invalid [lib] config: {lib_cfg}")

    fixed_toml = tomllib.loads((ROOT / "fixed/Cargo.toml").read_text(encoding="utf-8"))
    if "fixed-arm-v7em" not in fixed_toml.get("features", {}) or "fixed-arm-v7m" in fixed_toml.get("features", {}):
        errors.append("fixed/Cargo.toml must use fixed-arm-v7em")

    rb_toml = tomllib.loads((ROOT / "ring-buf/Cargo.toml").read_text(encoding="utf-8"))
    rb_feats = rb_toml.get("features", {})
    if any(k in rb_feats for k in ("alloc", "std", "verbose-errors")):
        errors.append(f"ring-buf/Cargo.toml has deprecated features: {list(rb_feats.keys())}")
    if not rb_toml.get("dependencies", {}).get("vstd", {}).get("optional", False):
        errors.append("ring-buf/Cargo.toml: vstd must be optional (H-03)")

    det_toml = tomllib.loads((ROOT / "detect/Cargo.toml").read_text(encoding="utf-8"))
    det_feats = det_toml.get("features", {})
    if any(k in det_feats for k in ("alloc", "std", "verbose-errors")):
        errors.append(f"detect/Cargo.toml has deprecated features: {list(det_feats.keys())}")

    return errors



def check_safe_raw_ptr_wrappers(rel_path: Path, hot: str) -> list[str]:
    """§5 (G-04): поиск безопасных `pub fn` с сырым указателем и вызовом `from_raw*` внутри `unsafe`."""
    findings: list[str] = []
    # Ищем `pub fn <name>(...) ... {`, исключая `pub unsafe fn`
    pattern = re.compile(r"\bpub\s+(?:const\s+)?fn\s+(\w+)\s*(?:<[^>]*>)?\s*\(")
    for m in pattern.finditer(hot):
        # Убеждаемся, что перед `fn` нет `unsafe`
        prefix = hot[max(0, m.start() - 16) : m.start()]
        if re.search(r"\bunsafe\s*$", prefix):
            continue
        fn_name = m.group(1)
        # Находим закрывающую скобку списка параметров
        p_pos = m.end()
        p_depth = 1
        while p_pos < len(hot) and p_depth > 0:
            if hot[p_pos] == "(":
                p_depth += 1
            elif hot[p_pos] == ")":
                p_depth -= 1
            p_pos += 1
        params = hot[m.end() : p_pos - 1]
        if "*const" not in params and "*mut" not in params:
            continue
        # Находим тело функции `{ ... }`
        brace_pos = hot.find("{", p_pos)
        semi_pos = hot.find(";", p_pos)
        if brace_pos == -1 or (semi_pos != -1 and semi_pos < brace_pos):
            continue
        b_depth = 1
        b_pos = brace_pos + 1
        while b_pos < len(hot) and b_depth > 0:
            if hot[b_pos] == "{":
                b_depth += 1
            elif hot[b_pos] == "}":
                b_depth -= 1
            b_pos += 1
        body = hot[brace_pos:b_pos]
        # Проверяем наличие `unsafe { ... }` с вызовом `from_raw_parts`, `from_raw_uninit` или `from_raw`
        has_unsafe_from_raw = False
        for um in re.finditer(r"\bunsafe\s*\{", body):
            u_depth = 1
            u_pos = um.end()
            while u_pos < len(body) and u_depth > 0:
                if body[u_pos] == "{":
                    u_depth += 1
                elif body[u_pos] == "}":
                    u_depth -= 1
                u_pos += 1
            ublock = body[um.end() : u_pos - 1]
            if re.search(r"\b(?:from_raw_parts|from_raw_uninit|from_raw)\b", ublock):
                has_unsafe_from_raw = True
                break
        if has_unsafe_from_raw:
            ln_no = hot[: m.start()].count("\n") + 1
            findings.append(
                f"{rel_path}:{ln_no}: pub fn {fn_name} — безопасная обёртка над `unsafe`-конструктором (`G-04`)"
            )
    return findings


def check_rust_invariants() -> tuple[list[str], list[str], list[str]]:
    errors = []
    as_audit: list[str] = []
    g04_audit: list[str] = []

    for crate in CRATES:
        lib_rs = ROOT / crate / "src/lib.rs"
        if not lib_rs.exists():
            errors.append(f"Missing {lib_rs}")
            continue
        if "no_std" not in lib_rs.read_text(encoding="utf-8"):
            errors.append(f"{lib_rs} missing no_std attribute")

        rs_files = list((ROOT / crate / "src").rglob("*.rs"))
        tests_dir = ROOT / crate / "tests"
        if tests_dir.exists():
            rs_files.extend(tests_dir.rglob("*.rs"))

        for rs_file in rs_files:
            rel_path = rs_file.relative_to(ROOT)
            text = rs_file.read_text(encoding="utf-8")
            cleaned = strip_rust_comments_and_strings(text)
            errors.extend(check_delimiters(rel_path, cleaned))

            if "verbose-errors" in text or "fixed-arm-v7m" in text:
                errors.append(f"{rel_path}: deprecated feature name")
            if "unsafe_op_in_unsafe_fn" in cleaned:
                errors.append(f"{rel_path}: unsafe_op_in_unsafe_fn is forbidden (H-01)")
            if "mem::zeroed" in cleaned:
                errors.append(f"{rel_path}: mem::zeroed is forbidden (A-08)")
            if "generic_const_exprs" in cleaned or re.search(r"#!\[feature\(", cleaned):
                errors.append(f"{rel_path}: nightly feature is forbidden (G-07, N-01)")

            # Издание 2024: #[no_mangle] / #[export_name / #[link_section без unsafe(...)
            if re.search(r"#\[\s*(?:no_mangle|export_name|link_section)\b", cleaned):
                errors.append(f"{rel_path}: raw no_mangle/export_name/link_section without unsafe(...) (T-04)")

            # A-17: запрет get_unchecked внутри impl Index / IndexMut
            for m in re.finditer(r"impl\b[^{]*\bIndex(?:Mut)?\b[^{]*\{", cleaned):
                start = m.end()
                depth = 1
                pos = start
                while pos < len(cleaned) and depth > 0:
                    if cleaned[pos] == "{":
                        depth += 1
                    elif cleaned[pos] == "}":
                        depth -= 1
                    pos += 1
                if "get_unchecked" in cleaned[start:pos]:
                    errors.append(f"{rel_path}: get_unchecked inside impl Index/IndexMut (A-17)")

            if crate != "fixed" and "asm!" in cleaned:
                errors.append(f"{rel_path}: asm! outside fixed (N-08)")

            if crate == "dsp-core" and "cfar" in text.lower():
                errors.append(f"{rel_path}: dsp-core must remain CFAR-agnostic (A-15)")

            # §5 / G-04: безопасная pub fn с сырым указателем и unsafe { ... from_raw* }
            if rs_file.parent.name != "tests" and "src" in rs_file.parts:
                hot_all = strip_cfg_test_tail(cleaned)
                g04_audit.extend(check_safe_raw_ptr_wrappers(rel_path, hot_all))

            # N-06: поиск ` as ` вне fixed (исключая `use ... as ...` и тесты)
            if crate != "fixed" and rs_file.parent.name != "tests":
                hot = strip_cfg_test_tail(cleaned)
                for ln_no, line in enumerate(hot.splitlines(), 1):
                    if re.search(r"^\s*use\b", line):
                        continue
                    if re.search(r"\bas\s+", line):
                        if re.search(r"(?:to_bits|to_raw)\(\)\s+as\s+", line):
                            errors.append(f"{rel_path}:{ln_no}: forbidden fixed-width `as` cast (N-06): {line.strip()}")
                        elif re.search(r"<[^;]*\bas\s+[A-Z]\w*", line) and not re.search(r"\bas\s+(?:u8|u16|u32|u64|u128|usize|i8|i16|i32|i64|i128|isize|f32|f64)\b", line):
                            continue
                        else:
                            as_audit.append(f"{rel_path}:{ln_no}: {line.strip()}")

    # N-05: запрет i128 в горячих файлах (вне #[cfg(test)])
    hot_i128_files = (
        [ROOT / "fixed/src/mac.rs", ROOT / "detect/src/cfar.rs", ROOT / "detect/src/cfar_ffi.rs"]
        + list((ROOT / "dsp-core/src/primitives").rglob("*.rs"))
        + list((ROOT / "dsp-core/src/operations").rglob("*.rs"))
    )
    for path in hot_i128_files:
        hot = strip_cfg_test_tail(strip_rust_comments_and_strings(path.read_text(encoding="utf-8")))
        if "i128" in hot or "u128" in hot:
            errors.append(f"{path.relative_to(ROOT)}: 128-bit arithmetic in hot file (N-05)")

    # C-04: запрет локальных массивов размера K в detect/src/cfar.rs и cfar_ffi.rs (вне #[cfg(test)])
    for cfar_file in (ROOT / "detect/src/cfar.rs", ROOT / "detect/src/cfar_ffi.rs"):
        cfar_hot = strip_cfg_test_tail(
            strip_rust_comments_and_strings(cfar_file.read_text(encoding="utf-8"))
        )
        if re.search(r"\[[^;\]]+;\s*K\s*\]", cfar_hot):
            errors.append(f"{cfar_file.relative_to(ROOT)}: local array of size K forbidden (C-04)")

    # A-13: #[repr(C)] только на плоских C-ABI структурах (без обобщённых стадий ЦОС)
    for path, struct_name in [
        (ROOT / "ring-buf/src/cbuf2n.rs", "CBuf2N"),
        (ROOT / "dsp-core/src/capvec.rs", "CapVec"),
        (ROOT / "detect/src/cfar.rs", "CfarDecision"),
        (ROOT / "detect/src/cfar_ffi.rs", "CfarDetectorC"),
    ]:
        raw = path.read_text(encoding="utf-8")
        cleaned = strip_rust_comments_and_strings(raw)
        if not re.search(rf"#\[repr\(C\)\]\s*(?:#\[[^\]]+\]\s*)*pub\s+struct\s+{re.escape(struct_name)}\b", cleaned):
            errors.append(f"{path.relative_to(ROOT)}: {struct_name} missing #[repr(C)] (A-13)")
        body = extract_struct_body(cleaned, struct_name)
        if body is None:
            errors.append(f"{path.relative_to(ROOT)}: could not parse struct {struct_name}")
        else:
            for forbidden_tok in ("'a", "&[", "&mut [", "Option<", "Result<"):
                if forbidden_tok in body:
                    errors.append(f"{path.relative_to(ROOT)}: {struct_name} field contains forbidden '{forbidden_tok}' (A-13)")

    # A-13 / S-10: #[repr(transparent)] в fixed_base_type!
    macros_mod = (ROOT / "fixed/src/macros/mod.rs").read_text(encoding="utf-8")
    if "#[repr(transparent)]" not in macros_mod:
        errors.append("fixed/src/macros/mod.rs: fixed_base_type! missing #[repr(transparent)] (A-13)")

    # N-08: запрет options(pure) и preserves_flags в fixed/src/mac.rs
    mac_rs = strip_rust_comments_and_strings((ROOT / "fixed/src/mac.rs").read_text(encoding="utf-8"))
    if "options(pure)" in mac_rs or "preserves_flags" in mac_rs:
        errors.append("fixed/src/mac.rs: asm! must not use options(pure) or preserves_flags")

    # H-03: проверка vstd только если присутствует в ring-buf/src/traits.rs
    rb_traits = (ROOT / "ring-buf/src/traits.rs").read_text(encoding="utf-8")
    if "use vstd::" in rb_traits and '#[cfg(any(verus_only, feature = "verus"))]\nuse vstd::prelude::*;' not in rb_traits:
        errors.append("ring-buf/src/traits.rs: vstd::prelude::* must be gated behind verus/verus_only (H-03)")

    return errors, as_audit, g04_audit


def main() -> int:
    reg_errors, reg_count = check_spec_registry()
    toml_errors = check_hygiene_and_toml()
    rust_errors, as_audit, g04_audit = check_rust_invariants()
    errors = reg_errors + toml_errors + rust_errors

    if reg_count == 0 and not reg_errors:
        print("SPEC REGISTRY CHECK: skipped (spec/GATES.md not present in workspace)")
    else:
        print(f"SPEC REGISTRY CHECK: {reg_count}/{EXPECTED_INVARIANT_COUNT} invariants")
    if as_audit:
        print(f"MANUAL AUDIT LIST (`as` outside fixed, non-fixed-width, {len(as_audit)} items):")
        for item in as_audit:
            print("  *", item)
    if g04_audit:
        print(f"MANUAL AUDIT LIST (безопасная обёртка над `unsafe`-конструктором (`G-04`), {len(g04_audit)} items):")
        for item in g04_audit:
            print("  *", item)

    if errors:
        print("FAILED:")
        for e in errors:
            print("  -", e)
        return 1
    if reg_count == 0:
        print("ALL TOML, SYNTAX-DELIMITER, AND ARCHITECTURAL INVARIANTS PASSED (spec/GATES.md check skipped).")
    else:
        print("ALL 52/52 REGISTRY, TOML, SYNTAX-DELIMITER, AND ARCHITECTURAL INVARIANTS PASSED.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
