"""SCP-68 offline comparison. Only the experiment depends on PyYAML."""
import json
from pathlib import Path
import re
import statistics
import timeit
import zlib

import yaml

ROOT = Path(__file__).parent


def pairs(items):
    result = {}
    for key, value in items:
        if key in result:
            raise ValueError(f"duplicate key {key!r}")
        result[key] = value
    return result


def convert(node):
    if isinstance(node, yaml.MappingNode):
        entries = []
        for key, value in node.value:
            if not isinstance(key, yaml.ScalarNode) or key.value == "<<":
                raise ValueError(f"invalid key at {key.start_mark}")
            entries.append((key.value, convert(value)))
        return pairs(entries)
    if isinstance(node, yaml.SequenceNode):
        return [convert(item) for item in node.value]
    # Only unquoted JSON integer literals become numbers. Preserve 001, dates,
    # hexadecimal-looking IDs, "on" and similar author text verbatim.
    if node.style is None and re.fullmatch(r"-?(0|[1-9][0-9]*)", node.value):
        return int(node.value)
    return node.value


def parse_yaml(raw):
    if len(raw) > 1 << 20:
        raise ValueError("input too large")
    depth = 0
    for event in yaml.parse(raw, Loader=yaml.BaseLoader):
        if isinstance(event, yaml.AliasEvent) or getattr(event, "anchor", None) or getattr(event, "tag", None):
            raise ValueError(f"anchors, aliases and tags prohibited at {event.start_mark}")
        if isinstance(event, yaml.CollectionStartEvent):
            depth += 1
            if depth > 32:
                raise ValueError(f"depth exceeds 32 at {event.start_mark}")
        if isinstance(event, yaml.CollectionEndEvent):
            depth -= 1
    node = yaml.compose(raw, Loader=yaml.BaseLoader)
    if not isinstance(node, yaml.MappingNode):
        raise ValueError("expected one material mapping")
    return convert(node)


def main():
    sample = (ROOT / "material.yaml").read_bytes().replace(b"\r\n", b"\n")
    expected = (ROOT / "material.json").read_bytes().strip()
    result = parse_yaml(sample)
    assert json.dumps(result, separators=(",", ":")).encode() == expected
    assert parse_yaml(b"code: 001")["code"] == "001"
    assert result["base"]["slot"][0][2] == 2**32 - 1
    for raw in (b"a: 1\na: 2", b"a: !custom 1", b"a: &x [1]\nb: *x",
                b"a: *unknown", b"a: " + b"["*32 + b"]"*32, b"a: 1\n---\nb: 2"):
        try:
            parse_yaml(raw)
        except (ValueError, yaml.YAMLError):
            continue
        raise AssertionError(raw)
    for label, data, parser in (
        ("JSON", expected, lambda raw: json.loads(raw, object_pairs_hook=pairs)),
        ("YAML", sample, parse_yaml),
    ):
        t = statistics.median(timeit.repeat(lambda: parser(data), number=100, repeat=5))
        print(label, len(data), len(zlib.compress(data, 6, wbits=-15)), round(t * 10000, 2))


if __name__ == "__main__":
    main()
