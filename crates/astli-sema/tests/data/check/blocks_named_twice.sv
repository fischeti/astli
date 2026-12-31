// A generate block's name is one declaration of its scope, whether or not
// it is built, so a second construct, a procedural block or a signal may not
// have it too. The arms of one `if` or `case` may share one, with those of an
// `if` or `case` nested in an arm without a block of its own.
module loops;
  for (genvar i = 0; i < 2; i++) begin : g_dup
    logic x;
  end
  for (genvar i = 0; i < 2; i++) begin : g_dup
    logic y;
  end
endmodule

module arms #(parameter int A = 0);
  if (A == 0) begin : g_one
  end else if (A == 1) begin : g_one
  end else
    case (A)
      2: begin : g_one
      end
      default: if (A > 3) begin : g_one
      end
    endcase

  if (A == 9) begin : g_one
  end

  case (A)
    0: begin : g_two
    end
    default: begin : g_two
      // In a scope of its own.
      if (A == 1) begin : g_two
      end
    end
  endcase
endmodule

module others;
  logic g_sig;
  if (1) begin : g_sig
  end

  if (1) begin : g_late
  end
  wire g_late;

  initial begin : p_dup
  end
  final begin : p_dup
  end
endmodule
