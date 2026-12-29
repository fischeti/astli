// A generate `if` is one member however many `else if`s follow it; a
// named block declares its name where it stands; a loop's genvar belongs to
// its header.
module m;
  if (W > 4) begin : big
    logic z;
  end else if (W > 2) begin
    logic z;
  end else
    assign y = 0;
  case (W)
    0, 1: begin : gen_small logic s; end
    default: ;
  endcase
  for (genvar i = 0; i < 4; i++) begin : g
    assign a[i] = b.c[i];
  end
  for (j = 0; j < 2; j = j + 1) gen_j: begin end
  begin : standalone
    logic w;
  end
  labelled: begin
    logic v;
  end
  generate
    logic in_region;
  endgenerate
endmodule

// An arm that is only another `if` or `case` is no block: a label in it is
// declared in the scope around the outer construct.
module nested #(parameter int A = 1) ();
  if (A > 0)
    case (A)
      1: begin : g_one end
      default: if (A > 4) begin : g_big end
    endcase
  else begin : g_one
  end
  if (A > 0) begin
    if (A > 1) begin : g_inner end
  end
endmodule
