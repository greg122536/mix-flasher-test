// Crack the safe: a code-breaking game in a serial monitor (115200). The safe has a secret
// 4-digit code. After each guess it tells you how many digits are right and in the right place
// (clicks), and how many are right but in the wrong place (rattles). Crack it in as few tries
// as you can; the Uno's LED flashes when it opens. Nothing to wire.
char code[5];
int tries;
int best = 0;

void newSafe() {
  for (int i = 0; i < 4; i++) code[i] = '0' + random(10);
  code[4] = 0;
  tries = 0;
  Serial.println();
  Serial.println("A new safe. Type a 4-digit guess and press Enter.");
}

void setup() {
  Serial.begin(115200);
  pinMode(LED_BUILTIN, OUTPUT);  // built-in LED
  randomSeed(analogRead(A5));
  newSafe();
}

void loop() {
  if (!Serial.available()) return;
  String g = Serial.readStringUntil('\n');
  g.trim();
  if (g.length() != 4) {
    Serial.println("Four digits, please.");
    return;
  }
  for (int i = 0; i < 4; i++)
    if (!isDigit(g[i])) {
      Serial.println("Digits only.");
      return;
    }
  tries++;
  int clicks = 0, rattles = 0;
  bool usedC[4] = {false}, usedG[4] = {false};
  for (int i = 0; i < 4; i++)
    if (g[i] == code[i]) {
      clicks++;
      usedC[i] = usedG[i] = true;
    }
  for (int i = 0; i < 4; i++) {
    if (usedG[i]) continue;
    for (int j = 0; j < 4; j++)
      if (!usedC[j] && g[i] == code[j]) {
        rattles++;
        usedC[j] = true;
        break;
      }
  }
  Serial.print(g);
  Serial.print("  clicks: ");
  Serial.print(clicks);
  Serial.print("  rattles: ");
  Serial.println(rattles);
  if (clicks == 4) {
    Serial.print("*** OPEN! Cracked in ");
    Serial.print(tries);
    Serial.println(" tries. ***");
    if (!best || tries < best) best = tries;
    Serial.print("Best so far: ");
    Serial.println(best);
    for (int i = 0; i < 6; i++) {
      digitalWrite(LED_BUILTIN, i % 2 == 0);
      delay(150);
    }
    newSafe();
  }
}
