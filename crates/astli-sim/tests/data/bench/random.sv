// Random numbers within what is asked of them.
module top;
  int unsigned a, b, sum;
  logic [3:0] few;
  byte signed_;
  int draws[16];
  bit wrong, differ;

  initial begin
    for (int i = 0; i < 200; i++) begin
      a = $urandom_range(10, 5);
      if (a < 5 || a > 10) wrong = 1;
      b = $urandom_range(3);
      if (b > 3) wrong = 1;
      if (!std::randomize(few) with { few > 3; few <= 12; few != 7; }) wrong = 1;
      if (few <= 3 || few > 12 || few == 7) wrong = 1;
      if (!std::randomize(a, b) with { a < 100; b < a; b > 50; }) wrong = 1;
      if (a >= 100 || b >= a || b <= 50) wrong = 1;
      if (!std::randomize(signed_) with { signed_ inside {[-3:3]}; }) wrong = 1;
      if (signed_ < -3 || signed_ > 3) wrong = 1;
    end
    foreach (draws[i]) draws[i] = $urandom;
    foreach (draws[i]) if (draws[i] != draws[0]) differ = 1;
    $display("%b %b", wrong, differ);
    $display("%0d", std::randomize(few) with { few > 3; few < 2; });
  end
endmodule
