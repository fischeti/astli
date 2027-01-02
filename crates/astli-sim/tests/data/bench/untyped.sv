// A mailbox without a type, which holds messages of any.
module top;
  class packet;
    int id;
    function new(int id); this.id = id; endfunction
  endclass
  mailbox any = new;
  initial begin
    automatic packet sent = new(7), got;
    automatic logic [11:0] number;
    automatic string text;
    any.put(sent);
    any.put(12'habc);
    any.put("text");
    $display("%0d", any.num());
    any.get(got);
    any.peek(number);
    any.get(number);
    any.get(text);
    $display("%0d %h %s", got.id, number, text);
    $finish;
  end
endmodule
