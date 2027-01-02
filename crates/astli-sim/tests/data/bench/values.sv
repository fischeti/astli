// What operators give.
module top;
  typedef enum logic [1:0] {Idle, Busy = 2, Done} state_e;
  typedef struct packed {
    logic [3:0] a;
    logic signed [3:0] b;
  } pair_t;

  logic [7:0] a = 8'b1010_0101, b = 8'h0f;
  logic signed [7:0] s = -8'sd100;
  logic [99:0] wide = '1;
  logic [3:0][7:0] bytes = 32'h01020304;
  pair_t pair = '{a: 4'd9, b: -4'sd3};
  state_e state = Busy;
  int i = -7;
  real x;

  initial begin
    $display("%b %b %b %b", a & b, a | b, a ^ b, ~a);
    $display("%b %b %b", a == b, a === 8'b1010_0101, a !== b);
    $display("%b %b %b", &b, |a, ^b);
    $display("%0d %0d %0d %0d", s >>> 2, s >> 2, s / 7, s % 7);
    $display("%0d %0d %0d", i / 2, i % 4, 2 ** 10);
    $display("%h %h", wide + 1, wide << 90);
    $display("%h %h %h", bytes[2], bytes[1:0], bytes[1][3:0]);
    bytes[3] = 8'hab;
    bytes[0][7:4] = 4'hc;
    bytes[i + 9] += 8'h10;
    $display("%h", bytes);
    $display("%0d %0d %h", pair.a, pair.b, pair);
    pair.b = pair.b - 1;
    $display("%0d %b", pair.b, pair.b < 0);
    $display("%0d %b %b", state, state inside {Idle, Done}, 5 inside {[1:4], [5:9]});
    casez (a)
      8'b1010_??11: $display("another");
      8'b1010_??01: $display("casez");
      default: $display("default");
    endcase
    case (1'b1)
      b[7]: $display("seven");
      b[3]: $display("three");
    endcase
    case (i) inside
      [-10:-5]: $display("low");
      default: $display("other");
    endcase
    bytes = {<<8{32'h01020304}};
    b = {<<{8'b0000_0111}};
    $display("%h %h", bytes, b);
    bytes = {<<byte{32'h01020304}};
    $display("%h", bytes);
    $display("%b", {2{2'b10, 1'b1}});
    b[2+:3] = 3'b010;
    b[7-:2] <<= 1;
    $display("%b", b);
    x = 7;
    x = x / 2 + 0.25;
    $display("%0.2f %0d %0d", x, int'(x), $rtoi(x));
    $display("%0d %0d", $clog2(100), $countones(8'b1011_0001));
    $display("%0d %0d %b", $signed(4'b1110), $unsigned(s), $onehot(a));
    i = 5;
    $display("%0d %0d %0d", i++, i--, ++i);
    i = 3 + (i = 4);
    $display("%0d", i);
  end
endmodule
