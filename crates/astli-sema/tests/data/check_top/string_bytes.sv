// A string literal fills an unpacked array of bytes from its left, whatever
// the array's size: of `byte`, or of any other 8-bit integral element. An
// array of wider elements, or of an enum, takes no text, and an integral
// value that is not text converts to no unpacked array.
module top;
  typedef enum bit [7:0] {A, B} letter_e;
  localparam byte Word [0:2] = "abc";
  byte b [3:0] = "hi2";
  byte c [0:4];
  bit [7:0] d [2] = "a";
  logic [7:0] e [0:12] = "hello world\n";
  byte f [] = "dyn";
  shortint wide [2] = "ab";
  letter_e letters [2] = "ab";
  logic [15:0] n;
  byte g [2];

  initial begin
    c = "five";
    c = {"fi", "ve"};
    g = n;
  end
endmodule
