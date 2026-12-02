"""List the radio's SSTV slots or save one as PNG: sstvslot.py PORT [SLOT OUT.png]."""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from ferrite_link import main  # noqa: E402


if __name__ == "__main__":
    args = sys.argv[1:]
    main([args[0], "sstv", *args[1:]] if args else [])
