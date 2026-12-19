// A pattern's variable is declared where its match guards: by the `if`, by
// the `case`'s item, or by the conditional, each with the type of the part
// it matches.
module top;
  typedef union tagged {
    void Invalid;
    logic [7:0] Valid;
  } maybe_t;

  maybe_t v;
  logic [7:0] y;

  initial begin
    if (v matches tagged Valid .n) y = n;
    case (v) matches
      tagged Valid .k : y = k;
      default : y = '0;
    endcase
    y = v matches tagged Valid .w ? w : 8'd1;
  end
endmodule
