"""Use the cJSON reader's decimal conversion for the printer's precision check."""
import argparse
import hashlib
from pathlib import Path

PINNED_MANAGED_CJSON = "607e756460fa0de37d20a7a9181f2de29c97bfb7ce5a0e6c2f548243836cd852"
PINNED_IDF_CJSON = "298581a04a36c0165da4b0aade235c23088cb2faa58651d720ea2f3706ed0b0d"


def patch(source):
    # Either archive can satisfy the linker. The SDK copy lacks three checks
    # present in the managed copy. Require byte identity before optimizing it.
    if hashlib.sha256(source).hexdigest() == PINNED_IDF_CJSON:
        setter = b"CJSON_PUBLIC(double) cJSON_SetNumberHelper(cJSON *object, double number)\n{\n"
        source = source.replace(setter, setter + b"""    if (object == NULL)
    {
        return (double)NAN;
    }

""", 1)
        guard = b"""    if (output_buffer->depth >= CJSON_NESTING_LIMIT)
    {
        return false; /* nesting is too deep */
    }

"""
        for marker in (b"    /* Compose the output array. */", b"    /* Compose the output: */"):
            source = source.replace(marker, guard + marker, 1)
    if hashlib.sha256(source).hexdigest() != PINNED_MANAGED_CJSON:
        raise ValueError("Review the updated ESP-IDF cJSON number printer")
    original = b'        if ((sscanf((char*)number_buffer, "%lg", &test) != 1) || !compare_double((double)test, d))'
    replacement = b"""        char *end;
        test = strtod((const char*)number_buffer, &end);
        if ((end == (char*)number_buffer) || !compare_double(test, d))"""
    if source.count(original) != 1:
        raise ValueError("Expected exactly one floating-point readback")
    return source.replace(original, replacement)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    result = patch(args.input.read_bytes())
    if not args.output.exists() or args.output.read_bytes() != result:
        args.output.write_bytes(result)
