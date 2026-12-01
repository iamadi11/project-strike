"""Tiny YAML-subset parser (stdlib only) for quality/gates.yaml.

Supports exactly what gates.yaml uses: block mappings, block sequences (of scalars or mappings),
flow sequences of scalars (`[a, b]`), plain / single- / double-quoted scalars, ints, floats,
true/false/null, and `#` comments. Anything else raises ValueError (fail closed).
ponytail: no anchors, multi-line strings or flow mappings — gates.yaml doesn't need them.
"""

from __future__ import annotations

import re

_INT = re.compile(r"^[-+]?\d+$")
_FLOAT = re.compile(r"^[-+]?\d+\.\d*$")


def _strip_comment(line: str) -> str:
    out, quote = [], None
    for i, ch in enumerate(line):
        if quote:
            if ch == quote:
                quote = None
        elif ch in "\"'":
            quote = ch
        elif ch == "#" and (i == 0 or line[i - 1] in " \t"):
            break
        out.append(ch)
    return "".join(out).rstrip()


def _scalar(text: str):
    t = text.strip()
    if t == "" or t in ("null", "~"):
        return None
    if len(t) >= 2 and t[0] == t[-1] and t[0] in "\"'":
        return t[1:-1]
    if t.startswith("[") and t.endswith("]"):
        inner = t[1:-1].strip()
        return [] if not inner else [_scalar(x) for x in _split_flow(inner)]
    if t[0] in "{&*|>!%@`":
        raise ValueError(f"unsupported YAML construct: {t!r}")
    if t in ("true", "false"):
        return t == "true"
    if _INT.match(t):
        return int(t)
    if _FLOAT.match(t):
        return float(t)
    return t


def _split_flow(inner: str) -> list[str]:
    parts, buf, quote = [], [], None
    for ch in inner:
        if quote:
            buf.append(ch)
            if ch == quote:
                quote = None
        elif ch in "\"'":
            quote = ch
            buf.append(ch)
        elif ch == ",":
            parts.append("".join(buf))
            buf = []
        else:
            buf.append(ch)
    parts.append("".join(buf))
    return [p.strip() for p in parts]


def _split_key(text: str):
    m = re.match(r"^([A-Za-z0-9_.\-]+):(?:\s+(.*))?$", text)
    if not m:
        return None
    return m.group(1), (m.group(2) or "")


def loads(src: str):
    lines = []
    for raw in src.splitlines():
        if "\t" in raw[: len(raw) - len(raw.lstrip())]:
            raise ValueError("tabs in indentation are not allowed")
        s = _strip_comment(raw)
        if s.strip():
            lines.append((len(s) - len(s.lstrip(" ")), s.strip()))
    value, pos = _parse_block(lines, 0, 0)
    if pos != len(lines):
        raise ValueError(f"unexpected content at line: {lines[pos][1]!r}")
    return value


def _parse_block(lines, pos, indent):
    if pos >= len(lines):
        return None, pos
    if lines[pos][1].startswith("- ") or lines[pos][1] == "-":
        return _parse_seq(lines, pos, lines[pos][0])
    return _parse_map(lines, pos, indent)


def _parse_map(lines, pos, indent):
    out = {}
    while pos < len(lines) and lines[pos][0] == indent:
        text = lines[pos][1]
        if text.startswith("-"):
            break
        kv = _split_key(text)
        if kv is None:
            raise ValueError(f"expected 'key: value', got {text!r}")
        key, rest = kv
        pos += 1
        if rest:
            out[key] = _scalar(rest)
        elif pos < len(lines) and lines[pos][0] > indent:
            out[key], pos = _parse_block(lines, pos, lines[pos][0])
        elif pos < len(lines) and lines[pos][0] == indent and lines[pos][1].startswith("- "):
            out[key], pos = _parse_seq(lines, pos, indent)
        else:
            out[key] = None
    if pos < len(lines) and lines[pos][0] > indent:
        raise ValueError(f"bad indentation at {lines[pos][1]!r}")
    return out, pos


def _parse_seq(lines, pos, indent):
    out = []
    while pos < len(lines) and lines[pos][0] == indent and lines[pos][1].startswith("-"):
        item = lines[pos][1][1:].strip()
        if not item:
            pos += 1
            val, pos = _parse_block(lines, pos, lines[pos][0]) if pos < len(lines) else (None, pos)
            out.append(val)
        elif _split_key(item) and not item.startswith(("'", '"', "[")):
            # mapping item: first key on the dash line, rest indented to the key's column
            child_indent = indent + 2
            sub = [(child_indent, item)]
            pos += 1
            while pos < len(lines) and lines[pos][0] > indent:
                sub.append(lines[pos])
                pos += 1
            val, used = _parse_map(sub, 0, child_indent)
            if used != len(sub):
                raise ValueError(f"bad indentation in sequence item near {sub[used][1]!r}")
            out.append(val)
        else:
            out.append(_scalar(item))
            pos += 1
    return out, pos


def load_file(path: str):
    with open(path, encoding="utf-8") as fh:
        return loads(fh.read())
