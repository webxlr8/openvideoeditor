/*
 * ove timeline projection, format 1
 * Edit the elements below and apply with `ove source apply`. This header is informational:
 * edits to it are ignored, except `rev`, which names the revision this file was printed from.
 *
 * timeline: tl_main "Main" · file: timeline.tsx
 * timelines: tl_main "Main", tl_cams "Interview cameras" (multicam), tl_intro "Intro"
 * aspect: 16:9
 * duration: 30s
 * tracks: 1 · items: 2
 *
 * media:
 *   name   id     type   duration  resolution  status
 *   cam_a  m_a    video  60s       -           -
 *   cam_b  m_b    video  60s       -           -
 *   lav    m_lav  audio  70s       -           -
 * cast: (none)
 * diagnostics: (none)
 * pending: 0
 * rev: 1762000000000
 */
export default (
  <timeline aspect="16:9">
    <track id="v1" name="Program" kind="video">
      <nest id="i_nest" start={0} end={4} timeline="tl_intro" />
      <multicam id="i_prog" start={4} end={30} in={2} timeline="tl_cams" angle="cam_b" audio={["lav1"]} />
    </track>
  </timeline>
);
