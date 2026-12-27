"""Exercise the camera pass against both patch sets without a game dump."""
from pathlib import Path
import sys
import unittest

PORT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PORT / 'tools'))
from mouse_camera import hook


def camera_lines(version):
    patch = PORT.parent / 'installer' / version / 'infamous-recomp/recompiled/ppu_recomp_000.cpp.patch'
    lines = patch.read_text(encoding='latin1').splitlines()
    result = []
    for i, line in enumerate(lines):
        if line.startswith('+') and 'ps3_pad_rstick_read(' in line:
            result.append(line[1:])
            if 'ctx->' in line:
                result.append(lines[i + 1][1:])
    return '\n'.join(result) + '\n'


class CameraTest(unittest.TestCase):
    def test_sites(self):
        for version in ('base-patches', 'versions/NPUA80480'):
            with self.subTest(version=version):
                source = camera_lines(version)
                for text in (source, source.replace(' DRAIN_TRAMPOLINE(ctx);', '')):
                    out = hook(text)
                    self.assertEqual(out.count('if (mouse_out) ps3_pad_mouse_camera(mouse_out);'), 2)
                    self.assertEqual(out.count('ctx->gpr[4] ? (uint32_t)ctx->gpr[5] : 0'), 2)
                    self.assertEqual(out.count('DRAIN_TRAMPOLINE'), text.count('DRAIN_TRAMPOLINE'))
                    with self.assertRaises(ValueError):
                        hook(out)
                with self.assertRaises(ValueError):
                    hook(source.replace('0x73FECu', '0x0u'))


if __name__ == '__main__':
    unittest.main()
