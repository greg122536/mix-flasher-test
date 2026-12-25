// Capture the flag box: the board makes its own little Wi-Fi network with a website full of
// puzzles, to practise the basics of web hacking safely. Find the 5 hidden flags (they look
// like FLAG{...}) with view-source, robots.txt, decoding, cookies and request headers, then
// submit them for points. Nothing here touches any other network or device.
// The network's name and password appear in a serial monitor (115200) at start, and change
// every time it starts. Join it and open http://192.168.4.1
// Works with the ESP32 board package 3.x and 4.x.
#include <WiFi.h>
#include <WebServer.h>
#include "board_light.h"

WebServer server(80);
bool found[5];
const char *FLAGS[5] = {"FLAG{view_source_wins}", "FLAG{robots_tell_all}", "FLAG{never_check_passwords_in_js}", "FLAG{cookies_are_not_security}", "FLAG{headers_can_be_anything}"};

String page(const String &title, const String &body) {
  return "<!doctype html><meta name=viewport content='width=device-width'><title>" + title +
         "</title><style>body{font-family:monospace;background:#111;color:#3f3;max-width:40em;margin:2em auto;padding:0 1em}a{color:#6cf}</style><h1>" +
         title + "</h1>" + body + "<p><a href=/>home</a> | <a href=/score>score</a></p>";
}

void home() {
  server.send(200, "text/html", page("Hack this box", "<p>Five flags are hidden on this site. Each looks like FLAG{...}.</p><ol><li>Look closer at this very page.</li><li>Robots aren't meant to read everything, but you can.</li><li>The <a href=/login>login page</a> checks the password somewhere silly.</li><li>The <a href=/vip>VIP room</a> believes whatever your browser tells it.</li><li>The <a href=/api/flag>API</a> wants a special header: X-Hacker: yes</li></ol><form action=/submit>Flag: <input name=flag size=40> <button>Submit</button></form><!-- " + String(FLAGS[0]) + " -->"));
}

void setup() {
  Serial.begin(115200);
  lightBegin();
  randomSeed(esp_random());
  String name = "CTF-box-" + String(random(1000, 9999));
  String pass = String(random(10000000, 99999999));
  WiFi.softAP(name.c_str(), pass.c_str());
  delay(500);
  Serial.printf("WIFI %s PASSWORD %s ADDRESS http://192.168.4.1\n", name.c_str(), pass.c_str());
  Serial.printf("Open http://%s/\n", WiFi.softAPIP().toString().c_str());

  server.on("/", home);
  server.on("/robots.txt", [] { server.send(200, "text/plain", "User-agent: *\nDisallow: /secret-admin\n"); });
  server.on("/secret-admin", [] {
    // Flag 2, base64 encoded: decoding it is part of the puzzle.
    server.send(200, "text/html", page("Admin", "<p>Nothing to see here. Just this: RkxBR3tyb2JvdHNfdGVsbF9hbGx9</p><p>(Hint: it ends with = sometimes, but not this time.)</p>"));
  });
  server.on("/login", [] {
    server.send(200, "text/html", page("Login", "<input id=p type=password placeholder=password> <button onclick=go()>Log in</button><p id=r></p><script>function go(){if(document.getElementById('p').value==='hunter2'){document.getElementById('r').textContent='Welcome! " + String(FLAGS[2]) + "'}else{document.getElementById('r').textContent='Wrong.'}}</script>"));
  });
  server.on("/vip", [] {
    String c = server.header("Cookie");
    if (c.indexOf("role=admin") >= 0) {
      server.send(200, "text/html", page("VIP room", "<p>Welcome, admin. " + String(FLAGS[3]) + "</p>"));
    } else {
      server.sendHeader("Set-Cookie", "role=guest; Path=/");
      server.send(200, "text/html", page("VIP room", "<p>Guests aren't allowed in. You've been given a cookie saying role=guest.</p>"));
    }
  });
  server.on("/api/flag", [] {
    if (server.header("X-Hacker") == "yes") server.send(200, "application/json", String("{\"flag\":\"") + FLAGS[4] + "\"}");
    else server.send(403, "application/json", "{\"error\":\"missing header X-Hacker: yes\"}");
  });
  server.on("/submit", [] {
    String f = server.arg("flag");
    f.trim();
    String msg = "Not a flag. Keep looking.";
    for (int i = 0; i < 5; i++)
      if (f == FLAGS[i]) {
        msg = found[i] ? "You already had that one." : "Correct! Flag " + String(i + 1) + " captured.";
        found[i] = true;
        Serial.printf("Flag %d captured.\n", i + 1);
      }
    server.send(200, "text/html", page("Submit", "<p>" + msg + "</p>"));
  });
  server.on("/score", [] {
    int n = 0;
    String list;
    for (int i = 0; i < 5; i++) {
      n += found[i];
      list += "<li>" + String(found[i] ? "captured" : "not yet") + "</li>";
    }
    server.send(200, "text/html", page("Score", "<p>" + String(n) + " of 5 flags.</p><ol>" + list + "</ol>" + (n == 5 ? "<p>All five! You've learned why the server must check everything itself.</p>" : "")));
  });
  const char *keep[] = {"Cookie", "X-Hacker"};
  server.collectHeaders(keep, 2);
  server.begin();
}

void loop() {
  server.handleClient();
  int n = 0;
  for (int i = 0; i < 5; i++) n += found[i];
  light(n == 5 ? 0 : 20, n == 5 ? 80 : 10 * n, 0);
}
