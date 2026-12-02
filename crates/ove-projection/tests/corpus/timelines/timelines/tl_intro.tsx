/*
 * ove timeline projection, format 1
 * Edit the elements below and apply with `ove source apply`. This header is informational:
 * edits to it are ignored, except `rev`, which names the revision this file was printed from.
 *
 * timeline: tl_intro "Intro" · file: timelines/tl_intro.tsx
 * timelines: tl_main "Main", tl_cams "Interview cameras" (multicam), tl_intro "Intro"
 * aspect: 9:16
 * duration: 4s
 * tracks: 1 · items: 1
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
  <timeline id="tl_intro" name="Intro" aspect="9:16" fps={25}>
    <track id="t_intro" name="Intro titles" kind="video">
      <text id="i_title" start={0} end={4} textContent="Intro" />
    </track>
  </timeline>
);
