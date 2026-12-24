// Wall wire finder: senses the 50/60 Hz electric field around live mains cables, without
// touching anything. A hint only: never drill or cut because of it, and switch the circuit off
// at the breaker before any work.
//
// Wiring (Uno or Nano): a 10 cm piece of wire in A0, and a 10 megohm resistor from A0 to GND.
// Nothing else. Hold the board by the USB cable end and slide the wire along the wall.
//
// Sends 10 lines a second over USB at 115200 baud: "MF1 <50 Hz level> <60 Hz level> <peak to peak>"
// for Mix Flasher's wall scan. The LED on pin 13 lights when the field is strong.

const int SENSE_PIN = A0;
const int N = 200;               // 200 samples at 2000 a second = 0.1 s, so 50 Hz and 60 Hz fall exactly on bins 5 and 6
const unsigned long STEP_US = 500;
int samples[N];

float level(int bin, float mean) {
  // Goertzel: the strength of one frequency, in ADC counts.
  float w = 2.0 * PI * bin / N, coeff = 2.0 * cos(w), s1 = 0, s2 = 0;
  for (int i = 0; i < N; i++) {
    float s = (samples[i] - mean) + coeff * s1 - s2;
    s2 = s1;
    s1 = s;
  }
  return sqrt(s1 * s1 + s2 * s2 - coeff * s1 * s2) / (N / 2);
}

void setup() {
  Serial.begin(115200);
  pinMode(LED_BUILTIN, OUTPUT);
}

void loop() {
  unsigned long next = micros();
  long sum = 0;
  int lo = 1023, hi = 0;
  for (int i = 0; i < N; i++) {
    while ((long)(micros() - next) < 0) {}
    next += STEP_US;
    samples[i] = analogRead(SENSE_PIN);
    sum += samples[i];
    lo = min(lo, samples[i]);
    hi = max(hi, samples[i]);
  }
  float mean = (float)sum / N;
  float l50 = level(5, mean), l60 = level(6, mean);
  digitalWrite(LED_BUILTIN, max(l50, l60) > 40 ? HIGH : LOW);
  Serial.print("MF1 ");
  Serial.print(l50, 1);
  Serial.print(' ');
  Serial.print(l60, 1);
  Serial.print(' ');
  Serial.println(hi - lo);
}
