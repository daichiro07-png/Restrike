#pragma once

typedef struct MouseMotion {
    long dx, dy;
    int captured;
} MouseMotion;

static inline void mouse_capture(MouseMotion* m, int captured)
{
    m->captured = captured;
    if (!captured) m->dx = m->dy = 0;
}

static inline void mouse_add(MouseMotion* m, long dx, long dy)
{
    if (!m->captured) return;
    m->dx += dx;
    m->dy += dy;
}

static inline MouseMotion mouse_take(MouseMotion* m)
{
    MouseMotion sample = *m;
    m->dx = m->dy = 0;
    return sample;
}

/* The camera integrates its input over a game tick. Express a displacement in
 * its rate units, without clipping fast flicks or filtering small movements. */
typedef struct MouseLook {
    float x, y;
    int moving, stopping;
} MouseLook;

static inline MouseLook mouse_look_frame(int was_moving, long dx, long dy,
                                         float dt, float speed, int invert_y)
{
    MouseLook look = {0};
    look.stopping = was_moving;
    if (!(dt > 0.0f && dt <= 1.0f) || !(speed >= 10.0f) || (!dx && !dy))
        return look;
    const float scale = 1.0f / (dt * speed);
    look.x = (float)dx * scale;
    look.y = (float)dy * (invert_y ? scale : -scale);
    look.moving = 1;
    look.stopping = 0;
    return look;
}
