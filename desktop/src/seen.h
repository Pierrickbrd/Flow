#pragma once

// The position past which a video of this duration is seen: where its end credits start, unless
// that is before its half or after its end, the markers then being of another cut; else nine
// tenths. 0 is no marker. seen_past of server/src/markers.rs: the server's own rule.
inline double seenPast(double duration, double credits)
{
    return credits >= duration / 2 && credits <= duration ? credits : duration * 0.9;
}
