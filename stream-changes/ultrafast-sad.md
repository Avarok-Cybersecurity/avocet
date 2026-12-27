presets: ultrafast
quality-run: 52057384744
measured: 8a892d54f1af5987b0bd026a4f32b3bf09c1fd4e

ultrafast decides by SAD instead of SATD: intra mode choice, B candidates and sub-sample
refinement. The lookahead keeps SATD, and every other preset keeps its streams.

This trades quality for speed; it is not a free gain. BD-rate against x264 ultrafast stays below 0
in every judged cell; the closest is pedestrian_area's VMAF, about -1 %.
