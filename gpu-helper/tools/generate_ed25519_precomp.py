from pathlib import Path
import struct

P = 2**255 - 19
D = (-121665 * pow(121666, P - 2, P)) % P
BASE_X = 15112221349535400772501151409588531511454012693041857206046113283949847762202
BASE_Y = 46316835694926478169428394003475163141307993866256225615783033603165251855960


def limbs(value: int) -> list[int]:
    return [(value >> (16 * index)) & 0xFFFF for index in range(16)]


def point_double(point: tuple[int, int]) -> tuple[int, int]:
    x, y = point
    product = (x * x * y * y) % P
    next_x = (2 * x * y * pow(1 + D * product, P - 2, P)) % P
    next_y = ((y * y + x * x) * pow(1 - D * product, P - 2, P)) % P
    return next_x, next_y


def main() -> None:
    encoded_base = bytearray(BASE_Y.to_bytes(32, "little"))
    encoded_base[31] |= (BASE_X & 1) << 7
    assert encoded_base.hex() == "5866666666666666666666666666666666666666666666666666666666666666"

    data = bytearray(struct.pack("<16H", *limbs((2 * D) % P)))
    point = (BASE_X, BASE_Y)
    for _ in range(256):
        x, y = point
        coordinates = [x, y, 1, (x * y) % P]
        for value in coordinates:
            data.extend(struct.pack("<16H", *limbs(value)))
        point = point_double(point)

    output = Path(__file__).resolve().parents[1] / "kernels" / "ed25519_precomp.bin"
    output.write_bytes(data)
    print(output)


if __name__ == "__main__":
    main()
