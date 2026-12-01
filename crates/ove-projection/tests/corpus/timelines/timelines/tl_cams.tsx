/*
 * ove timeline projection, format 1
 * Edit the elements below and apply with `ove source apply`. This header is informational:
 * edits to it are ignored, except `rev`, which names the revision this file was printed from.
 *
 * timeline: tl_cams "Interview cameras" (multicam) · file: timelines/tl_cams.tsx
 * timelines: tl_main "Main", tl_cams "Interview cameras" (multicam), tl_intro "Intro"
 * aspect: 16:9
 * duration: 70s
 * tracks: 3 · items: 3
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
  <timeline id="tl_cams" name="Interview cameras" aspect="16:9" kind="multicam">
    <track id="cam_a" name="Camera A" kind="video" role="angle" label="Wide">
      <clip id="i_a" start={0} end={60} src="cam_a" />
    </track>
    <track id="cam_b" name="Camera B" kind="video" role="both">
      <clip id="i_b" start={1.5} end={61.5} src="cam_b" />
    </track>
    <track id="lav1" name="Lav" kind="audio" role="mic">
      <audio id="i_lav" start={0} end={70} src="lav" />
    </track>
  </timeline>
);
