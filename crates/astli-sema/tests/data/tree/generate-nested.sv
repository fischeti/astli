// An arm of an `if` or a `case` that is only another one, without `begin`
// and `end`, is no scope of its own: the blocks inside are the outer
// construct's, named for its place and by the labels as if written there.
// A loop is no such arm, and nor is its body.
module leaf #(parameter int I = 0) ();
endmodule

module top #(parameter int A = 1, B = 2, parameter int Unset) ();
  if (A == 1)
    if (B == 2) leaf u_if ();
    else leaf u_else ();

  case (B)
    2: if (A == 0) leaf u_never ();
       else case (A) 1: leaf u_deep (); endcase
    default: leaf u_default ();
  endcase

  if (A == 1)
    case (B)
      1: begin : g_named leaf u_one (); end
      default: begin : g_named leaf u_two (); end
    endcase
  else begin : g_named
    leaf u_outer ();
  end

  if (A == 1) begin
    if (B == 2) leaf u_block ();
  end

  if (A == 1)
    for (genvar i = 0; i < 1; i++)
      if (B == 2) leaf u_loop ();

  // Nothing is built, but the construct is counted.
  if (A == 1)
    if (B == 1) leaf u_none ();

  if (A == 1)
    if (Unset == 1) begin : g_unset leaf u_unset (); end
    else leaf u_unset ();
  if (Unset == 1)
    if (A == 1) begin : g_known leaf u_known (); end
    else leaf u_known ();

  // A path to it has its name.
  if (A == 1)
    if (B == 2) begin : g_path leaf u_set (); end
  defparam g_path.u_set.I = 7;

  if (A == 1) leaf u_last ();
endmodule
