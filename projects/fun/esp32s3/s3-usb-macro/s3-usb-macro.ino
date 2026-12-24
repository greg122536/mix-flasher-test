// USB macro button for your own computer: press BOOT (or a button you wire) and the S3 types a
// phrase or presses a shortcut. It only types when you press the button. US keyboard layout.
// Don't store passwords in it: anyone holding the board can read what it types.
//
// Parts: optionally a push button from GPIO 5 to GND.
// Use the socket marked "USB" (not "UART"): that is the one that acts as a keyboard.
// Set it in a serial monitor (115200), on either socket:
//   text Best regards, Sam         types this
//   keys ctrl+alt+t                presses this (ctrl, alt, shift, super + a letter, f1-f12,
//                                  enter, tab, esc, delete, up, down, left, right)
// To write another program later, if it doesn't start by itself: hold BOOT, tap RESET, let go.
const int BUTTON_PIN = 5;  // optional push button to GND (BOOT works too)
#include <Preferences.h>
#include "USB.h"
#include "USBHIDKeyboard.h"
#include "board_light.h"
#include "link.h"

USBHIDKeyboard keyboard;
Preferences prefs;
String text, keys;

uint8_t keyCode(const String &k) {
  if (k == "ctrl") return KEY_LEFT_CTRL;
  if (k == "alt") return KEY_LEFT_ALT;
  if (k == "shift") return KEY_LEFT_SHIFT;
  if (k == "super") return KEY_LEFT_GUI;
  if (k == "enter") return KEY_RETURN;
  if (k == "tab") return KEY_TAB;
  if (k == "esc") return KEY_ESC;
  if (k == "delete") return KEY_DELETE;
  if (k == "up") return KEY_UP_ARROW;
  if (k == "down") return KEY_DOWN_ARROW;
  if (k == "left") return KEY_LEFT_ARROW;
  if (k == "right") return KEY_RIGHT_ARROW;
  if (k.length() > 1 && k[0] == 'f') {
    int n = k.substring(1).toInt();
    if (n >= 1 && n <= 12) return KEY_F1 + n - 1;
  }
  return k.length() == 1 ? k[0] : 0;
}

void type() {
  if (keys.length()) {
    int from = 0;
    while (from < (int)keys.length()) {
      int plus = keys.indexOf('+', from);
      if (plus < 0) plus = keys.length();
      uint8_t code = keyCode(keys.substring(from, plus));
      if (code) keyboard.press(code);
      from = plus + 1;
    }
    delay(50);
    keyboard.releaseAll();
  } else {
    keyboard.print(text);
  }
}

void setup() {
  keyboard.begin();
  USB.begin();
  linkBegin(115200);
  lightBegin();
  pinMode(0, INPUT_PULLUP);
  pinMode(BUTTON_PIN, INPUT_PULLUP);
  prefs.begin("macro");
  text = prefs.getString("text", "Hello from my ESP32-S3!");
  keys = prefs.getString("keys", "");
  light(0, 30, 0);
}

void loop() {
  String line = linkLine();
  if (line.startsWith("text ")) {
    text = line.substring(5);
    keys = "";
  } else if (line.startsWith("keys ")) {
    keys = line.substring(5);
    keys.toLowerCase();
  }
  if (line.startsWith("text ") || line.startsWith("keys ")) {
    prefs.putString("text", text);
    prefs.putString("keys", keys);
    out.println("Saved. Press the button to use it.");
  }
  static bool was = false;
  bool now = digitalRead(0) == LOW || digitalRead(BUTTON_PIN) == LOW;
  if (now && !was) {
    light(0, 0, 80);
    type();
    light(0, 30, 0);
  }
  was = now;
  delay(30);
}
