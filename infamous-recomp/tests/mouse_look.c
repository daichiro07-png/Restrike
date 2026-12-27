/* Standalone regression test: cc tests/mouse_look.c -lm -o mouse_test */
#include "../../ps3recomp/libs/input/mouse_look.h"
#include <assert.h>
#include <math.h>

int main(void)
{
    MouseMotion motion = {0};
    mouse_add(&motion, 99, 99);
    mouse_capture(&motion, 1);
    mouse_add(&motion, 4, -3);
    mouse_add(&motion, -1, 2);
    MouseMotion sample = mouse_take(&motion);
    assert(sample.dx == 3 && sample.dy == -1);
    sample = mouse_take(&motion);
    assert(!sample.dx && !sample.dy);
    mouse_add(&motion, 20, 40);
    mouse_capture(&motion, 0); /* menu, Alt or focus loss */
    mouse_add(&motion, 1, 1);
    mouse_capture(&motion, 1);
    sample = mouse_take(&motion);
    assert(!sample.dx && !sample.dy);

    const int fps[] = {30, 60, 120, 144, 360};
    for (unsigned i = 0; i < sizeof fps / sizeof *fps; ++i) {
        const float dt = 1.0f / fps[i];
        double x = 0, y = 0;
        for (int j = 0; j < fps[i]; ++j) {
            MouseLook look = mouse_look_frame(j != 0, 1440 / fps[i], -720 / fps[i], dt, 450, 0);
            assert(look.moving && !look.stopping);
            x += look.x * dt;
            y += look.y * dt;
        }
        assert(fabs(x - 3.2) < 1e-6 && fabs(y - 1.6) < 1e-6);
    }
    MouseLook flick = mouse_look_frame(0, 800, -1, 0.01f, 450, 0);
    MouseLook inverted = mouse_look_frame(0, 800, -1, 0.01f, 225, 1);
    assert(flick.x > 8 && flick.y > 0);
    assert(inverted.y == -2 * flick.y && inverted.x == 2 * flick.x);
    MouseLook stop = mouse_look_frame(1, 0, 0, 0.01f, 450, 0);
    assert(!stop.moving && stop.stopping && !stop.x && !stop.y);
    assert(!mouse_look_frame(stop.moving, 0, 0, 0.01f, 450, 0).stopping);
    assert(!mouse_look_frame(0, 1, 1, 0, 450, 0).moving);
    assert(!mouse_look_frame(0, 1, 1, NAN, 450, 0).moving);
    return 0;
}
