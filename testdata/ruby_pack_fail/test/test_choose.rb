# frozen_string_literal: true

require "minitest/autorun"
require "choose"

class ChooseTest < Minitest::Test
  def test_positive
    assert_equal "pos", choose(1)
  end

  def test_negative
    assert_equal "pos", choose(-1)
  end
end
