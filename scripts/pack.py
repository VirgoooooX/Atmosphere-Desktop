"""Snapshot the eight approved layers from a local Studio images directory."""
import json, pathlib, sys, zlib
root = pathlib.Path(sys.argv[1])
layers = "clear spring autumn winter snow mist night snowfield".split()
data = [(root / f"mountain-{key}-v1.webp").read_bytes() for key in layers]
manifest = dict(format=1, id=sys.argv[2], name=sys.argv[3], version=int(sys.argv[4]),
                exposure=1, layers=layers, lengths=list(map(len, data)))
body = json.dumps(manifest).encode() + b"\n" + b"".join(data)
pathlib.Path(sys.argv[5]).write_bytes(zlib.crc32(body).to_bytes(4, 'little') + body)
