"""Tiny Xtream Codes mock: player_api.php + /live,/movie,/series media with Range support."""
import base64, json, os, re, sys, time
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler
from urllib.parse import urlparse, parse_qs

MEDIA = os.path.join(os.path.dirname(os.path.abspath(__file__)), "media")
U, P = "demo", "secret"
PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 8899
BASE = f"http://127.0.0.1:{PORT}"
b64 = lambda s: base64.b64encode(s.encode()).decode()
now = lambda: int(time.time())

def api(q):
    if q.get("username") != U or q.get("password") != P:
        return {"user_info": {"auth": 0}}
    a = q.get("action")
    if a is None:
        return {"user_info": {"username": U, "auth": 1, "status": "Active", "exp_date": str(now() + 86400 * 90),
                              "active_cons": "0", "max_connections": "2", "allowed_output_formats": ["ts", "m3u8"]},
                "server_info": {"url": "localhost", "port": "8899", "timestamp_now": now()}}
    if a == "get_live_categories":
        return [{"category_id": "1", "category_name": "News", "parent_id": 0}, {"category_id": 2, "category_name": "Sports"}]
    if a == "get_live_streams":
        def icon(i):  # mix of working logos, missing logos and broken URLs
            if i % 5 == 0: return ""
            if i % 7 == 0: return f"{BASE}/logo/missing-{i}.png"
            return f"{BASE}/logo/{i}.svg"
        chans = [{"num": i, "name": f"Channel {i} " + ("News" if i % 2 else "Sports"), "stream_id": i,
                  "category_id": "1" if i % 2 else "2", "stream_icon": icon(i), "epg_channel_id": None} for i in range(1, 2001)]
        c = q.get("category_id")
        return [x for x in chans if c is None or x["category_id"] == c]
    if a == "get_short_epg":
        shows = [("Morning Show", "Talk and news about everything."), ("Weather", ""),
                 ("Documentary: Test Patterns", "The history of the colour bar, from 1950 to today."),
                 ("Evening News", "The day's headlines."), ("Movie: Static", "A thriller set in a broadcast tower."),
                 ("Late Talk", "Guests and music."), ("Night Loop", "")]
        t = now() - 600; out = []
        for i, (title, desc) in enumerate(shows):
            dur = [1800, 600, 2700, 900, 5400, 3600, 7200][i]
            out.append({"title": b64(title), "description": b64(desc), "start_timestamp": str(t), "stop_timestamp": str(t + dur)})
            t += dur
        limit = int(q.get("limit", 4))
        return {"epg_listings": out[:limit]}
    if a == "get_vod_categories":
        return [{"category_id": "10", "category_name": "Action"}]
    if a == "get_vod_streams":
        titles = ["Test Movie", "Another Movie", "The Pattern Strikes Back", "Color Bars Forever", "Night of the Sine Wave",
                  "Signal Lost", "Return of the Testcard", "Pixel Heist", "Static", "Broadcast", "The Long Scan",
                  "Interlaced", "Frame Drop", "Buffering", "Keyframe", "Aspect Ratio", "Overscan", "Letterbox",
                  "Vertical Hold", "Snow"]
        movies = [{"name": t + ("" if i < 20 else " II"), "stream_id": 500 + i, "rating": str(5 + (i * 7) % 50 / 10),
                   "container_extension": "mp4", "category_id": "10",
                   "added": str(1700000000 + (i * 7919) % 40 * 86400),
                   "stream_icon": "" if i % 6 == 5 else f"{BASE}/poster/{500 + i}.svg"}
                  for i, t in enumerate(titles * 2)]
        return movies
    if a == "get_vod_info":
        return {"info": {"plot": "A test pattern goes on an adventure.", "genre": "Action", "releasedate": "2026-01-01", "duration": "00:02:00", "rating": "7.5"},
                "movie_data": {"stream_id": 500, "container_extension": "mp4"}}
    if a == "get_series_categories":
        return [{"category_id": "20", "category_name": "Drama"}]
    if a == "get_series":
        names = ["Test Series", "Breaking Signal", "The Scanline", "Stranger Pixels", "Better Call Static",
                 "House of Frames", "The Testcard Crown", "Bandwidth", "Dark Channel", "Lost Signal", "Mad Bars",
                 "True Detective Mode", "The Buffer", "Peaky Pixels", "Game of Tones"]
        return [{"series_id": 900 + i, "name": n, "genre": "Drama", "category_id": "20",
                 "plot": f"{n}: a gripping story about test patterns.",
                 "cover": "" if i % 5 == 4 else f"{BASE}/poster/{900 + i}.svg"} for i, n in enumerate(names)]
    if a == "get_series_info":
        return {"info": {"name": "Test Series", "genre": "Drama"}, "episodes": {
            "1": [{"id": "9001", "episode_num": 1, "title": "Pilot", "container_extension": "mp4", "season": 1, "info": {"plot": "It begins."}},
                  {"id": "9002", "episode_num": "2", "title": "Second", "container_extension": "mp4", "season": 1, "info": []}],
            "2": [{"id": 9003, "episode_num": 1, "title": "Return", "container_extension": "mp4", "season": 2}]}}
    return []

class H(BaseHTTPRequestHandler):
    def do_GET(self):
        u = urlparse(self.path)
        if u.path == "/player_api.php":
            q = {k: v[0] for k, v in parse_qs(u.query).items()}
            body = json.dumps(api(q)).encode()
            self.send_response(200); self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body); return
        lm = re.match(r"^/logo/(\d+)\.svg$", u.path)
        if lm:
            n = int(lm[1]); hue = (n * 47) % 360
            shape = [  # vary the shape so channels are easy to tell apart
                '<circle cx="80" cy="45" r="26" fill="#fff"/>',
                '<path d="M54 68 80 20 106 68z" fill="#fff"/>',
                '<rect x="56" y="21" width="48" height="48" rx="6" fill="#fff"/>',
                '<path d="M80 17 108 45 80 73 52 45z" fill="#fff"/>',
            ][n % 4]
            body = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 90">'
                    f'<rect width="160" height="90" rx="14" fill="hsl({hue},70%,45%)"/>{shape}</svg>').encode()
            self.send_response(200); self.send_header("Content-Type", "image/svg+xml")
            self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body); return
        pm = re.match(r"^/poster/(\d+)\.svg$", u.path)
        if pm:
            n = int(pm[1]); hue = (n * 61) % 360
            body = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 300">'
                    f'<defs><linearGradient id="g" x2="0" y2="1"><stop stop-color="hsl({hue},65%,45%)"/>'
                    f'<stop offset="1" stop-color="hsl({(hue + 40) % 360},70%,15%)"/></linearGradient></defs>'
                    f'<rect width="200" height="300" fill="url(#g)"/>'
                    f'<circle cx="100" cy="120" r="{30 + n % 30}" fill="#fff" fill-opacity=".85"/>'
                    f'<rect x="30" y="230" width="140" height="14" rx="7" fill="#fff" fill-opacity=".7"/>'
                    f'<rect x="55" y="254" width="90" height="10" rx="5" fill="#fff" fill-opacity=".45"/></svg>').encode()
            self.send_response(200); self.send_header("Content-Type", "image/svg+xml")
            self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body); return
        m = re.match(r"^/(live|movie|series)/([^/]+)/([^/]+)/(\d+)\.(\w+)$", u.path)
        if not m or m[2] != U or m[3] != P:
            self.send_error(404); return
        kind, sid = m[1], int(m[4])
        # Movie 501 ("Another Movie") has two audio languages and subtitles.
        name = {"live": "live1.ts" if sid % 2 else "live2.ts"}.get(kind, "movie_multi.mp4" if sid == 501 else "movie.mp4")
        path = os.path.join(MEDIA, name); size = os.path.getsize(path)
        start, end = 0, size - 1
        r = self.headers.get("Range")
        if r and (rm := re.match(r"bytes=(\d*)-(\d*)", r)):
            start = int(rm[1] or 0); end = int(rm[2]) if rm[2] else size - 1
            self.send_response(206); self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        else:
            self.send_response(200)
        self.send_header("Content-Type", "video/mp2t" if name.endswith(".ts") else "video/mp4")
        self.send_header("Accept-Ranges", "bytes"); self.send_header("Content-Length", str(end - start + 1)); self.end_headers()
        with open(path, "rb") as f:
            f.seek(start); left = end - start + 1
            try:
                while left > 0 and (chunk := f.read(min(65536, left))):
                    self.wfile.write(chunk); left -= len(chunk)
            except (BrokenPipeError, ConnectionResetError):
                pass
    def log_message(self, *a): pass

ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
