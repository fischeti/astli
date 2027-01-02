// A class with parameters is read once for each set of them, from outside it
// and through what it extends; inside it, its name alone is the one around.
package p;
  class base #(parameter int W = 4, type id_t = logic);
    typedef logic [W-1:0] word_t;
    word_t word;
    id_t ids [$];
    base #(W, id_t) next;
    base same;
    function word_t get(word_t given = '1);
      return given;
    endfunction
    static function int width();
      return W;
    endfunction
  endclass

  class wide extends base #(16, byte);
    rand int extra;
    function new(int unsigned extra = 3);
      this.extra = extra;
    endfunction
    function word_t both();
      return word + super.word;
    endfunction
  endclass
endpackage

module top;
  import p::*;
  base by_default;
  base #(8) narrow;
  wide w;
  localparam int A = base#(8)::width();
  localparam int B = wide::width();
  initial begin
    by_default = new;
    w = new(8'd7);
    w = new();
    by_default.word = w.word;
    narrow.word = narrow.get(w.next.word);
    narrow.same.next.word = 1;
    w.ids.push_back(w.extra);
    w.word = w.both() + w.get();
  end
endmodule
