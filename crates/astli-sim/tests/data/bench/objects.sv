// Objects that are randomized: what their constraints promise, counted.
package p;
  typedef enum logic [2:0] { Idle = 0, Read = 2, Write = 3, Flush = 6 } op_e;
  class base;
    rand logic [7:0] length;
    rand op_e op;
    int drawn;
    int most = 16;
    constraint c_length { length > 0; length <= most; }
    constraint c_op { op inside {Read, Write}; }
    function void pre_randomize(); drawn++; endfunction
    virtual function string name(); return "base"; endfunction
  endclass
  class burst extends base;
    rand int unsigned addr;
    rand int offset;
    rand logic [95:0] wide;
    int plain = 7;
    string log = "";
    // In place of that of the class extended.
    constraint c_op { op dist {Read := 3, Write := 1, Flush := 0}; }
    constraint c_addr {
      addr inside {[32'h100:32'h1ff], [32'h8000_0000:32'h8000_00ff]};
      addr[1:0] == 0;
      if (op == Read) offset inside {[-4:-1]}; else offset == 100;
      (length > 8) -> addr < 32'h1000;
    }
    function void post_randomize(); log = {log, op == Read ? "r" : "w"}; endfunction
    virtual function string name(); return "burst"; endfunction
    function int again(int below);
      int length = 3;
      return randomize() with { length < below; length > local::length; };
    endfunction
  endclass
endpackage

module top;
  import p::*;
  class dice;
    rand int value;
    constraint c { value dist { [1:5] := 1, 6 := 5, [10:19] :/ 10 }; }
  endclass

  int ok, counts [string], bad;
  function void count(string what, bit is);
    if (is) counts[what]++;
  endfunction

  initial begin
    automatic burst b = new();
    automatic base as_base = b;
    automatic base plain = new();
    automatic dice d = new();
    automatic int limit = 5, sixes = 0, high = 0;
    for (int i = 0; i < 400; i++) begin
      ok = as_base.randomize();
      if (ok != 1 || b.length == 0 || b.length > 16) bad++;
      if (!(b.addr inside {[32'h100:32'h1ff], [32'h8000_0000:32'h8000_00ff]})) bad++;
      if (b.addr % 4 != 0 || !(b.op inside {Read, Write}) || b.plain != 7) bad++;
      if (b.op == Read ? !(b.offset inside {[-4:-1]}) : b.offset != 100) bad++;
      if (b.length > 8 && b.addr >= 32'h1000) bad++;
      count("read", b.op == Read);
      count("far", b.addr[31]);
      count("wide", ^b.wide);
    end
    $display("%0d bad, drawn %0d, %0d posted", bad, b.drawn, b.log.len());
    $display("%b %b %b", counts["read"] > 240, counts["far"] > 50, counts["wide"] > 120);

    repeat (50) begin
      if (!plain.randomize() with { length < limit; op == Write; }) bad++;
      if (plain.length >= 5 || plain.length == 0 || plain.op != Write) bad++;
      if (b.again(9) != 1 || b.length <= 3 || b.length >= 9) bad++;
    end
    $display("%0d bad", bad);

    // None of its own constraints allows this.
    plain.length = 3;
    ok = plain.randomize() with { length > 20; };
    $display("%0d, still %0d", ok, plain.length);
    plain.most = 100;
    ok = plain.randomize() with { length > 20; };
    $display("%0d %b", ok, plain.length > 20);

    repeat (4000) begin
      void'(d.randomize());
      if (!(d.value inside {[1:6], [10:19]})) bad++;
      if (d.value == 6) sixes++;
      if (d.value > 9) high++;
    end
    $display("%0d bad, %b %b", bad, sixes inside {[800:1200]}, high inside {[1800:2200]});
    $finish;
  end
endmodule
