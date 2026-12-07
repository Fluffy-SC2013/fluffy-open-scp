# Pinned migration reference

Python models and historical evidence copied from the rendering revision recorded
in provenance.json. They are development references, excluded from Cargo packages.
No proprietary game binary, decompiled game source, or third-party C++ source is
bundled. Original source/test bytes are unchanged; historical Markdown links retain
their original repository context and may not resolve inside this snapshot.

Run self-contained reference tests from repository root after setting TMP and TEMP
to an existing project tmp/ child (also use PYTHONDONTWRITEBYTECODE=1):

    python -m unittest discover -s crates/sc-argscript/research/python -p 'test_argscript_*.py'

Evidence extraction and corpus CLI defaults retain original repository assumptions;
use explicit input/output paths and original external fixtures. Rust migration status
is in ../DESIGN.md. Future edits go into Rust with compatibility cases; this snapshot
remains the extraction baseline rather than a second production implementation.
